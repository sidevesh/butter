use std::{
    collections::HashMap,
    ffi::{CStr, OsStr},
    fs, io,
    io::Read,
    mem::{self, MaybeUninit},
    os::{
        raw::c_char,
        unix::prelude::{AsFd, AsRawFd, OsStrExt},
    },
    path::{Path, PathBuf},
    ptr::addr_of_mut,
    process::{Command, Stdio},
    sync::Arc,
    thread,
    time::Duration,
};

use nix::errno::Errno;
use uuid::Uuid;
use zbus::{Connection, zvariant::Optional};

use crate::{filesystem::Filesystem, subvolume::{SnapshotMetadata, HookExecutionInfo}, write_as_json};

use super::{
    ioctl::{self, BtrfsDevInfoArgs, BtrfsFsInfoArgs, BTRFS_LABEL_SIZE},
    mnt_entry::MntEntries,
};

fn fs_info<T: AsFd>(fd: T) -> io::Result<(BtrfsFsInfoArgs, Vec<BtrfsDevInfoArgs>)> {
    let mut ret = MaybeUninit::<BtrfsFsInfoArgs>::uninit();
    let fd = fd.as_fd();
    unsafe { ioctl::btrfs_fs_info(fd.as_raw_fd(), ret.as_mut_ptr())? };
    let fs_info = unsafe { ret.assume_init() };
    let mut dev_vec = Vec::with_capacity(fs_info.num_devices as usize);
    for i in 0..=fs_info.max_id {
        if dev_vec.len() == fs_info.num_devices as usize {
            break;
        }
        match device_info(fd, i) {
            Ok(dev_info) => dev_vec.push(dev_info),
            Err(e) => {
                if e == Errno::ENODEV {
                    continue;
                } else {
                    return Err(e.into());
                }
            }
        }
    }

    Ok((fs_info, dev_vec))
}

fn device_info<T: AsFd>(fd: T, device_id: u64) -> nix::Result<BtrfsDevInfoArgs> {
    let mut ret = MaybeUninit::<BtrfsDevInfoArgs>::uninit();
    let ptr = ret.as_mut_ptr();

    unsafe {
        addr_of_mut!((*ptr).devid).write(device_id);
        addr_of_mut!((*ptr).uuid).write(mem::zeroed());
    }

    unsafe { ioctl::btrfs_dev_info(fd.as_fd().as_raw_fd(), ret.as_mut_ptr())? };

    Ok(unsafe { ret.assume_init() })
}

fn fs_label_from_mounted<T: AsFd>(fd: T) -> nix::Result<String> {
    let mut out: [c_char; BTRFS_LABEL_SIZE] = [0; BTRFS_LABEL_SIZE];
    unsafe {
        ioctl::btrfs_get_fslabel(fd.as_fd().as_raw_fd(), &mut out)?;
    }
    let ret = unsafe { CStr::from_ptr(out.as_ptr()) };
    Ok(ret.to_string_lossy().to_string())
}

fn subvol_id_from_mnt_options(options: &str) -> Option<u64> {
    for seg in options.split(',') {
        if seg.starts_with("subvolid=") {
            return seg[9..].parse::<u64>().ok();
        }
    }
    None
}

/// Get all mounted Btrfs filesystems.
/// This probably has a lot of edge case such as seed devices and what's not
pub fn read_all_mounted_btrfs_fs() -> io::Result<Vec<Filesystem>> {
    let f = fs::File::open("/proc/self/mounts")?;
    let entries = MntEntries::new(io::BufReader::new(f));

    let mut ret = HashMap::<Uuid, Filesystem>::new();

    for entry in entries {
        if let Ok(entry) = entry {
            if entry.fs_type != "btrfs" {
                continue;
            }
            // Skip loop devices to avoid showing them in the filesystem selector
            if entry.spec.starts_with("/dev/loop") {
                continue;
            }
            let mnt_path = &entry.target.ok_or(io::ErrorKind::InvalidData)?;
            let file = fs::File::open(mnt_path)?;

            let (fs_info, dev_infos) = fs_info(&file)?;

            let fs_uuid = Uuid::from_bytes(fs_info.fsid);

            let subvol_id =
                subvol_id_from_mnt_options(&entry.options).ok_or(io::ErrorKind::InvalidData)?;

            if ret.contains_key(&fs_uuid) {
                ret.get_mut(&fs_uuid)
                    .unwrap()
                    .mounts
                    .entry(subvol_id)
                    .or_insert(Vec::new())
                    .push(mnt_path.to_owned());
                continue;
            }

            ret.insert(
                fs_uuid,
                Filesystem {
                    label: fs_label_from_mounted(&file)?,
                    uuid: fs_uuid,
                    devices: dev_infos
                        .iter()
                        .map(|dev| unsafe {
                            PathBuf::from(OsStr::from_bytes(
                                CStr::from_ptr(dev.path.as_ptr() as *const c_char).to_bytes(),
                            ))
                        })
                        .collect(),
                    mounts: HashMap::from([(subvol_id, vec![mnt_path.to_owned()])]),
                },
            );
        }
    }
    Ok(ret.into_values().collect())
}

/// Create a regular snapshot, save butter specific metadata, conditionally make it read-only
pub fn create_butter_snapshot(src_mnt: &Path, dst_mnt: &Path, readonly: bool, pre_hook_info: Option<HookExecutionInfo>, schedule_uuid: Option<Uuid>, run_id: Option<Uuid>) -> io::Result<()> {
    eprintln!("DEBUG: create_butter_snapshot called with src={}, dst={}", src_mnt.display(), dst_mnt.display());
    
    let src_subvol_path = libbtrfsutil::subvolume_path(src_mnt).or_else(|e| Err(e.os_error()))?;
    eprintln!("DEBUG: src_subvol_path={}", src_subvol_path.display());
    
    if let Some(dst_parent) = dst_mnt.parent() {
        eprintln!("DEBUG: creating parent directory: {}", dst_parent.display());
        fs::create_dir_all(dst_parent)?;
    }
    
    eprintln!("DEBUG: about to call CreateSnapshotOptions::new().create()");
    libbtrfsutil::CreateSnapshotOptions::new()
        .create(src_mnt, dst_mnt)
        .or_else(|e| {
            eprintln!("DEBUG: CreateSnapshotOptions failed with error: {:?}", e);
            Err(e.os_error())
        })?;
    let metadata_dir = dst_mnt.join(".butter");
    fs::create_dir_all(&metadata_dir)?;

    let metadata = SnapshotMetadata {
        created_from: src_subvol_path,
        uuid: libbtrfsutil::subvolume_info(dst_mnt)
            .or_else(|e| Err(e.os_error()))?
            .uuid(),
        schedule_uuid,
        run_id,
        pre_snapshot_hook: pre_hook_info.unwrap_or_default(),
        post_snapshot_hook: Default::default(),
    };
    write_as_json(&metadata_dir.join("info.json"), &metadata)?;

    libbtrfsutil::set_subvolume_read_only(&dst_mnt, readonly).or_else(|e| Err(e.os_error()))?;
    Ok(())
}

/// Update snapshot metadata with post-hook execution information
pub fn update_snapshot_post_hook_metadata(dst_mnt: &Path, post_hook_info: HookExecutionInfo) -> io::Result<()> {
    // Temporarily make snapshot writable
    libbtrfsutil::set_subvolume_read_only(dst_mnt, false).or_else(|e| Err(e.os_error()))?;
    
    let metadata_dir = dst_mnt.join(".butter");
    let metadata_path = metadata_dir.join("info.json");
    
    if let Ok(metadata_bytes) = fs::read(&metadata_path) {
        if let Ok(mut metadata) = serde_json::from_slice::<SnapshotMetadata>(&metadata_bytes) {
            metadata.post_snapshot_hook = post_hook_info;
            write_as_json(&metadata_path, &metadata)?;
        }
    }
    
    // Make snapshot read-only again
    libbtrfsutil::set_subvolume_read_only(dst_mnt, true).or_else(|e| Err(e.os_error()))?;
    Ok(())
}

/// Get the source subvolume name from a snapshot path by looking at mount information
fn get_source_subvolume_name(snapshot_path: &Path) -> Option<String> {
    // Try to determine the source subvolume by checking the snapshot's parent directory
    // and matching it against known mount points from /proc/mounts
    
    let snapshot_parent = snapshot_path.parent()?;
    
    // Read /proc/mounts to find the subvolume that corresponds to this snapshot directory
    if let Ok(f) = fs::File::open("/proc/self/mounts") {
        let entries = MntEntries::new(io::BufReader::new(f));
        
        for entry in entries {
            if let Ok(entry) = entry {
                if entry.fs_type != "btrfs" {
                    continue;
                }
                
                if let Some(mount_path) = &entry.target {
                    // Check if this mount point corresponds to our snapshot's parent directory
                    if snapshot_parent.starts_with(mount_path) {
                        // Extract subvolume name from mount options
                        for option in entry.options.split(',') {
                            if option.starts_with("subvol=") {
                                let subvol_name = &option[7..]; // Skip "subvol="
                                // Remove leading slash and return just the subvolume name
                                return Some(subvol_name.trim_start_matches('/').to_string());
                            }
                        }
                    }
                }
            }
        }
    }
    
    // Fallback: try to infer from the path structure
    // For paths like /.snapshots/*, infer root subvolume (@)
    // For paths like /home/.snapshots/*, infer home subvolume (@home)
    if let Some(path_str) = snapshot_path.to_str() {
        if path_str.starts_with("/home/.snapshots/") {
            Some("@home".to_string())
        } else if path_str.starts_with("/.snapshots/") {
            Some("@".to_string())
        } else {
            // Try to extract from the path structure
            let parts: Vec<&str> = path_str.split('/').collect();
            if parts.len() >= 3 {
                // Look for patterns like /mount_point/.snapshots/snapshot_name
                let mount_part = parts[1];
                match mount_part {
                    "" => Some("@".to_string()), // Root filesystem
                    "home" => Some("@home".to_string()),
                    other => Some(format!("@{}", other)),
                }
            } else {
                None
            }
        }
    } else {
        None
    }
}

/// Send snapshot to mounted Btrfs sparse file with progress tracking
pub fn send_snapshot_to_sparsefile(
    snapshot_path: &Path,
    parent_snapshot_path: Option<&Path>,
    backup_mount_point: &Path,
    connection: Option<Arc<Connection>>,
    rule_uuid: Option<String>,
    run_id: Option<uuid::Uuid>,
) -> io::Result<()> {
    eprintln!("DEBUG: send_snapshot_to_sparsefile called");
    eprintln!("DEBUG: snapshot_path={}", snapshot_path.display());
    eprintln!("DEBUG: parent_snapshot_path={:?}", parent_snapshot_path.map(|p| p.display()));
    eprintln!("DEBUG: backup_mount_point={}", backup_mount_point.display());

    // Get snapshot info for validation (we'll use it for organization)
    let _snapshot_info = libbtrfsutil::subvolume_info(snapshot_path)
        .or_else(|e| Err(io::Error::new(io::ErrorKind::Other, e.to_string())))?;
    
    // Extract the subvolume name from the snapshot path for organization
    let snapshot_name = snapshot_path.file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("unknown_snapshot");
    
    // Get the actual subvolume name by finding the source subvolume that the snapshot was created from
    let source_subvol_name = get_source_subvolume_name(snapshot_path)
        .unwrap_or_else(|| "unknown_source".to_string());

    // Create organized directory structure: /backup_mount/snapshots/source_subvol/
    let snapshots_dir = backup_mount_point.join("snapshots").join(source_subvol_name);
    fs::create_dir_all(&snapshots_dir)?;
    
    eprintln!("DEBUG: snapshots_dir={}", snapshots_dir.display());
    eprintln!("DEBUG: snapshot will be received as: {}", snapshot_name);

    // Build btrfs send command
    let mut send_cmd = Command::new("btrfs");
    send_cmd.arg("send");
    
    if let Some(parent) = parent_snapshot_path {
        send_cmd.arg("-p").arg(parent);
    }
    
    send_cmd.arg(snapshot_path);
    send_cmd.stdout(Stdio::piped());
    send_cmd.stderr(Stdio::piped());

    // Build btrfs receive command
    let mut receive_cmd = Command::new("btrfs");
    receive_cmd.arg("receive");
    receive_cmd.arg(&snapshots_dir);
    receive_cmd.stdin(Stdio::piped());
    receive_cmd.stdout(Stdio::piped());
    receive_cmd.stderr(Stdio::piped());

    eprintln!("DEBUG: Starting btrfs send command: {:?}", send_cmd);
    eprintln!("DEBUG: Starting btrfs receive command: {:?}", receive_cmd);

    // Start both processes
    let mut send_process = send_cmd.spawn()
        .map_err(|e| io::Error::new(io::ErrorKind::Other, format!("Failed to start btrfs send: {}", e)))?;

    let mut receive_process = receive_cmd.spawn()
        .map_err(|e| io::Error::new(io::ErrorKind::Other, format!("Failed to start btrfs receive: {}", e)))?;

    // Get handles for piping data
    let send_stdout = send_process.stdout.take()
        .ok_or_else(|| io::Error::new(io::ErrorKind::Other, "Failed to get send stdout"))?;

    let receive_stdin = receive_process.stdin.take()
        .ok_or_else(|| io::Error::new(io::ErrorKind::Other, "Failed to get receive stdin"))?;

    // Spawn a thread to pipe data with progress tracking
    let connection_clone = connection.clone();
    let snapshots_dir_clone = snapshots_dir.clone();
    let snapshot_name_clone = snapshot_name.to_string();
    let rule_uuid_clone = rule_uuid.clone();
    let run_id_clone = run_id.clone();
    
    let pipe_handle = thread::spawn(move || -> io::Result<()> {
        use std::io::{BufReader, BufWriter, Read, Write};
        
        let mut reader = BufReader::new(send_stdout);
        let mut writer = BufWriter::new(receive_stdin);
        let mut buffer = [0u8; 64 * 1024]; // 64KB buffer
        let mut total_bytes = 0u64;
        let mut last_progress_update = std::time::Instant::now();
        
        loop {
            match reader.read(&mut buffer) {
                Ok(0) => break, // EOF
                Ok(bytes_read) => {
                    writer.write_all(&buffer[..bytes_read])?;
                    writer.flush()?;
                    total_bytes += bytes_read as u64;
                    
                    // Send progress update every 1000ms to avoid flooding D-Bus
                    let now = std::time::Instant::now();
                    if now.duration_since(last_progress_update) >= Duration::from_millis(1000) {
                        last_progress_update = now;
                        
                        // Calculate transfer rate in MB/s based on time elapsed
                        let elapsed_secs = now.duration_since(std::time::Instant::now() - Duration::from_secs(1)).as_secs_f64().max(0.001);
                        let transfer_rate_mb = (total_bytes as f64) / (1024.0 * 1024.0 * elapsed_secs);
                        
                        // Send D-Bus signal for progress update if connection is available
                        if let Some(ref conn) = connection_clone {
                            let conn = conn.clone();
                            let _backup_path = format!("{}/{}", snapshots_dir_clone.display(), snapshot_name_clone);
                            
                            // Create a new runtime for signal emission since we're in a blocking context
                            if let Ok(rt) = tokio::runtime::Runtime::new() {
                                let _ = rt.block_on(async {
                                    send_backup_progress_signal(
                                        &conn,
                                        &rule_uuid_clone.as_ref().map(|s| s.as_str()).unwrap_or(""),
                                        &run_id_clone.map(|id| id.to_string()).unwrap_or_else(|| "".to_string()),
                                        1, // current_subvolume_index - single subvolume operation
                                        1, // total_subvolumes - single subvolume operation
                                        &snapshot_name_clone,
                                        2, // current_phase_index - transferring data (assuming 3 phases: init, transfer, finalize)
                                        3, // total_phases
                                        "Transferring data",
                                        Optional::from(Some(total_bytes)), // bytes_transferred - only for transfer phase
                                        Optional::from(None), // total_bytes unknown during transfer
                                        Optional::from(Some(transfer_rate_mb)), // transfer_rate_mb - only for transfer phase
                                        false,
                                    ).await
                                });
                            }
                        }
                    }
                }
                Err(e) => return Err(e),
            }
        }
        
        // Final progress update if connection is available
        if let Some(ref conn) = connection_clone {
            let elapsed_secs = std::time::Instant::now().duration_since(last_progress_update).as_secs_f64().max(0.001);
            let transfer_rate_mb = (total_bytes as f64) / (1024.0 * 1024.0 * elapsed_secs);
            let conn = conn.clone();
            let _backup_path = format!("{}/{}", snapshots_dir_clone.display(), snapshot_name_clone);
            
            // Create a new runtime for signal emission since we're in a blocking context
            if let Ok(rt) = tokio::runtime::Runtime::new() {
                let _ = rt.block_on(async {
                    send_backup_progress_signal(
                        &conn,
                        &rule_uuid_clone.as_ref().map(|s| s.as_str()).unwrap_or(""),
                        &run_id_clone.map(|id| id.to_string()).unwrap_or_else(|| "".to_string()),
                        1, // current_subvolume_index - single subvolume operation
                        1, // total_subvolumes - single subvolume operation
                        &snapshot_name_clone,
                        3, // current_phase_index - completed (finalize phase)
                        3, // total_phases
                        "Completed",
                        Optional::from(Some(total_bytes)), // bytes_transferred - final total
                        Optional::from(Some(total_bytes)), // total_bytes known at completion
                        Optional::from(Some(transfer_rate_mb)), // transfer_rate_mb - final rate
                        true, // completed
                    ).await
                });
            }
        }
        
        eprintln!("DEBUG: Data piping completed, total bytes: {}", total_bytes);
        Ok(())
    });

    // Wait for the pipe thread to complete
    pipe_handle.join()
        .map_err(|_| io::Error::new(io::ErrorKind::Other, "Pipe thread panicked"))?
        .map_err(|e| io::Error::new(io::ErrorKind::Other, format!("Piping failed: {}", e)))?;

    // Wait for both processes to complete
    let send_status = send_process.wait()
        .map_err(|e| io::Error::new(io::ErrorKind::Other, format!("Failed to wait for send process: {}", e)))?;

    let receive_status = receive_process.wait()
        .map_err(|e| io::Error::new(io::ErrorKind::Other, format!("Failed to wait for receive process: {}", e)))?;

    // Check send process result
    if !send_status.success() {
        let mut stderr = String::new();
        if let Some(mut stderr_handle) = send_process.stderr.take() {
            let _ = stderr_handle.read_to_string(&mut stderr);
        }
        return Err(io::Error::new(
            io::ErrorKind::Other,
            format!("btrfs send failed with status: {}, stderr: {}", send_status, stderr)
        ));
    }

    // Check receive process result
    if !receive_status.success() {
        let mut stderr = String::new();
        if let Some(mut stderr_handle) = receive_process.stderr.take() {
            let _ = stderr_handle.read_to_string(&mut stderr);
        }
        return Err(io::Error::new(
            io::ErrorKind::Other,
            format!("btrfs receive failed with status: {}, stderr: {}", receive_status, stderr)
        ));
    }

    // Make the received snapshot read-only
    let received_snapshot_path = snapshots_dir.join(snapshot_name);
    eprintln!("DEBUG: Making received snapshot read-only: {}", received_snapshot_path.display());
    
    libbtrfsutil::set_subvolume_read_only(&received_snapshot_path, true)
        .or_else(|e| Err(io::Error::new(io::ErrorKind::Other, 
            format!("Failed to set received snapshot as read-only: {}", e))))?;

    eprintln!("DEBUG: Backup completed successfully to {}", received_snapshot_path.display());
    eprintln!("DEBUG: Received snapshot is now read-only");
    Ok(())
}

/// Fake version of send_snapshot_to_sparsefile that simulates backup over 2 minutes
pub fn fake_send_snapshot_to_sparsefile(
    snapshot_path: &Path,
    parent_snapshot_path: Option<&Path>,
    backup_mount_point: &Path,
    connection: Option<Arc<Connection>>,
    rule_uuid: Option<String>,
    run_id: Option<uuid::Uuid>,
) -> io::Result<()> {
    eprintln!("DEBUG: fake_send_snapshot_to_sparsefile called");
    eprintln!("DEBUG: snapshot_path={}", snapshot_path.display());
    eprintln!("DEBUG: parent_snapshot_path={:?}", parent_snapshot_path.map(|p| p.display()));
    eprintln!("DEBUG: backup_mount_point={}", backup_mount_point.display());

    // Get snapshot info for validation (we'll use it for organization)
    let _snapshot_info = libbtrfsutil::subvolume_info(snapshot_path)
        .or_else(|e| Err(io::Error::new(io::ErrorKind::Other, e.to_string())))?;
    
    // Extract the subvolume name from the snapshot path for organization
    let snapshot_name = snapshot_path.file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("unknown_snapshot");
    
    // Get the actual subvolume name by finding the source subvolume that the snapshot was created from
    let source_subvol_name = get_source_subvolume_name(snapshot_path)
        .unwrap_or_else(|| "unknown_source".to_string());

    // Create organized directory structure: /backup_mount/snapshots/source_subvol/
    let snapshots_dir = backup_mount_point.join("snapshots").join(source_subvol_name);
    
    eprintln!("DEBUG: snapshots_dir={}", snapshots_dir.display());
    eprintln!("DEBUG: snapshot will be received as: {}", snapshot_name);

    eprintln!("DEBUG: Starting fake backup simulation (30 seconds)");

    // Simulate backup over 30 seconds with realistic phases
    let total_duration = Duration::from_secs(30);
    let update_interval = Duration::from_millis(1000);
    let total_updates = total_duration.as_millis() / update_interval.as_millis();
    
    // Simulate a 100MB backup for realistic progress display
    let total_fake_bytes = 100 * 1024 * 1024u64; // 100MB
    let bytes_per_update = total_fake_bytes / total_updates as u64;
    
    // Define backup phases with durations
    let phases = vec![
        ("Initializing", Duration::from_secs(5)),
        ("Reading metadata", Duration::from_secs(10)),
        ("Transferring data", Duration::from_secs(40)),
        ("Finalizing", Duration::from_secs(5)),
    ];
    
    let connection_clone = connection.clone();
    let snapshots_dir_clone = snapshots_dir.clone();
    let snapshot_name_clone = snapshot_name.to_string();
    let rule_uuid_clone = rule_uuid.clone();
    let run_id_clone = run_id.clone();
    
    let simulation_handle = thread::spawn(move || -> io::Result<()> {
        let start_time = std::time::Instant::now();
        let mut total_bytes = 0u64;
        let mut update_count = 0u64;
        let mut _current_phase_start = start_time;
        let mut current_phase_index = 0;
        
        while start_time.elapsed() < total_duration {
            thread::sleep(update_interval);
            
            update_count += 1;
            total_bytes = std::cmp::min(total_fake_bytes, bytes_per_update * update_count);
            
            // Determine current phase
            let elapsed = start_time.elapsed();
            let mut phase_elapsed = Duration::ZERO;
            let mut phase_name = "Initializing";
            let mut phase_index = 0;
            
            for (idx, (name, duration)) in phases.iter().enumerate() {
                if elapsed < phase_elapsed + *duration {
                    phase_name = name;
                    phase_index = idx;
                    _current_phase_start = start_time + phase_elapsed;
                    break;
                }
                phase_elapsed += *duration;
            }
            
            // Calculate current item within phase (simulated progress within phase)
            let _phase_progress = if current_phase_index != phase_index {
                current_phase_index = phase_index;
                0
            } else {
                let phase_duration = phases[phase_index].1;
                let phase_elapsed = elapsed.saturating_sub(phase_elapsed);
                ((phase_elapsed.as_millis() * 100) / phase_duration.as_millis()) as u32
            };
            
            let _current_item = _phase_progress;
            let _total_items = 100; // Represent phase progress as percentage
            
            // Calculate elapsed time and transfer rate
            let elapsed_secs = start_time.elapsed().as_secs_f64().max(0.001);
            let transfer_rate_mb = (total_bytes as f64) / (1024.0 * 1024.0 * elapsed_secs);
            
            // Send D-Bus signal for progress update if connection is available
            if let Some(ref conn) = connection_clone {
                let conn = conn.clone();
                let _backup_path = format!("{}/{}", snapshots_dir_clone.display(), snapshot_name_clone);
                let is_completed = start_time.elapsed() >= total_duration;
                
                // Create a new runtime for signal emission since we're in a blocking context
                if let Ok(rt) = tokio::runtime::Runtime::new() {
                    let _ = rt.block_on(async {
                        // Determine if we're in transfer phase to set bytes appropriately
                        let (bytes_transferred_for_progress, total_bytes_for_progress) = if phase_name == "Transferring data" {
                            (Optional::from(Some(total_bytes)), Optional::from(Some(total_fake_bytes))) // Show determinate progress for transfer
                        } else {
                            (Optional::from(None), Optional::from(None)) // Indeterminate progress for other phases
                        };
                        
                        send_backup_progress_signal(
                            &conn,
                            &rule_uuid_clone.as_ref().map(|s| s.as_str()).unwrap_or(""),
                            &run_id_clone.map(|id| id.to_string()).unwrap_or_else(|| "".to_string()),
                            1, // current_subvolume_index - single subvolume operation
                            1, // total_subvolumes - single subvolume operation
                            &snapshot_name_clone,
                            (phase_index + 1) as u32, // current_phase_index (1-based)
                            phases.len() as u32, // total_phases
                            phase_name,
                            bytes_transferred_for_progress,
                            total_bytes_for_progress,
                            if phase_name == "Transferring data" { Optional::from(Some(transfer_rate_mb)) } else { Optional::from(None) }, // transfer_rate_mb - only for transfer phase
                            is_completed,
                        ).await
                    });
                }
            }
            
            if start_time.elapsed() >= total_duration {
                break;
            }
        }
        
        // Final progress update if connection is available
        if let Some(ref conn) = connection_clone {
            let elapsed_secs = start_time.elapsed().as_secs_f64().max(0.001);
            let transfer_rate_mb = (total_fake_bytes as f64) / (1024.0 * 1024.0 * elapsed_secs);
            let conn = conn.clone();
            let _backup_path = format!("{}/{}", snapshots_dir_clone.display(), snapshot_name_clone);
            
            // Create a new runtime for signal emission since we're in a blocking context
            if let Ok(rt) = tokio::runtime::Runtime::new() {
                let _ = rt.block_on(async {
                    send_backup_progress_signal(
                        &conn,
                        &rule_uuid_clone.as_ref().map(|s| s.as_str()).unwrap_or(""),
                        &run_id_clone.map(|id| id.to_string()).unwrap_or_else(|| "".to_string()),
                        1, // current_subvolume_index - single subvolume operation
                        1, // total_subvolumes - single subvolume operation
                        &snapshot_name_clone,
                        4, // current_phase_index - completed (final phase)
                        4, // total_phases (matches the phases vector length)
                        "Completed",
                        Optional::from(Some(total_fake_bytes)), // bytes_transferred - final total
                        Optional::from(Some(total_fake_bytes)), // total_bytes known at completion
                        Optional::from(Some(transfer_rate_mb)), // transfer_rate_mb - final rate
                        true, // completed
                    ).await
                });
            }
        }
        
        eprintln!("DEBUG: Fake backup simulation completed, total bytes: {}", total_fake_bytes);
        Ok(())
    });

    // Wait for the simulation thread to complete
    simulation_handle.join()
        .map_err(|_| io::Error::new(io::ErrorKind::Other, "Simulation thread panicked"))?
        .map_err(|e| io::Error::new(io::ErrorKind::Other, format!("Simulation failed: {}", e)))?;

    let fake_received_snapshot_path = snapshots_dir.join(snapshot_name);
    eprintln!("DEBUG: Fake backup completed successfully to {}", fake_received_snapshot_path.display());
    eprintln!("DEBUG: Fake received snapshot simulation complete");
    Ok(())
}

/// Send D-Bus signal for backup progress updates
async fn send_backup_progress_signal(
    connection: &Connection,
    rule_uuid: &str,
    run_id: &str,
    current_subvolume_index: u32,
    total_subvolumes: u32,
    current_subvolume: &str,
    current_phase_index: u32,
    total_phases: u32,
    current_phase: &str,
    bytes_transferred: Optional<u64>, // None for non-transfer phases
    total_bytes: Optional<u64>, // None for indeterminate progress
    transfer_rate_mb: Optional<f64>, // None for non-transfer phases
    completed: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    // Emit the signal directly using the connection
    connection.emit_signal(
        None::<&str>, // destination
        "/org/zhangyuannie/Butter1", // path
        "org.zhangyuannie.Butter1", // interface
        "BackupProgress", // signal name
        &(rule_uuid, run_id, current_subvolume_index, total_subvolumes, current_subvolume, current_phase_index, total_phases, current_phase, bytes_transferred, total_bytes, transfer_rate_mb, completed), // body
    ).await?;
    
    Ok(())
}

/// Helper function to send backup progress signal synchronously
pub fn send_backup_progress_sync(
    connection: Option<Arc<Connection>>,
    rule_uuid: Option<String>,
    run_id: Option<uuid::Uuid>,
    current_subvolume_index: Option<u32>, // None for non-subvolume operations
    total_subvolumes: Option<u32>, // None for non-subvolume operations
    current_subvolume: Option<&str>, // None for non-subvolume operations
    current_phase_index: u32,
    total_phases: u32,
    current_phase: &str,
    bytes_transferred: Optional<u64>, // None for non-transfer phases
    total_bytes: Optional<u64>, // None for indeterminate progress
    transfer_rate_mb: Optional<f64>, // None for non-transfer phases
    completed: bool,
) {
    if let Some(ref conn) = connection {
        let rule_uuid_str = rule_uuid.as_ref().map(|s| s.as_str()).unwrap_or("");
        let run_id_str = run_id.map(|id| id.to_string()).unwrap_or_else(|| "".to_string());
        
        if let Ok(rt) = tokio::runtime::Runtime::new() {
            let _ = rt.block_on(async {
                send_backup_progress_signal(
                    conn,
                    &rule_uuid_str,
                    &run_id_str,
                    current_subvolume_index.unwrap_or(0), // Use 0 as placeholder for non-subvolume operations
                    total_subvolumes.unwrap_or(0), // Use 0 as placeholder for non-subvolume operations
                    current_subvolume.unwrap_or(""), // Use empty string as placeholder for non-subvolume operations
                    current_phase_index,
                    total_phases,
                    current_phase,
                    bytes_transferred,
                    total_bytes,
                    transfer_rate_mb,
                    completed,
                ).await
            });
        }
    }
}

/// Send D-Bus signal for deletion progress updates
pub async fn send_deletion_progress_signal(
    connection: &Connection,
    snapshot_path: &str,
    current_item: u32,
    total_items: u32,
    completed: bool,
    success: bool,
    error_message: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    // Emit the signal directly using the connection
    connection.emit_signal(
        None::<&str>, // destination
        "/org/zhangyuannie/Butter1", // path
        "org.zhangyuannie.Butter1", // interface
        "DeletionProgress", // signal name
        &(snapshot_path, current_item, total_items, completed, success, error_message), // body
    ).await?;
    
    Ok(())
}
