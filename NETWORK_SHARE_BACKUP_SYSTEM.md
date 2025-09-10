# Network Share Backup System for Butter

## Overview

This document outlines the network share backup system implementation for the Butter Btrfs snapshot management tool. The system enables storing Btrfs snapshots on remote network shares (specifically SMB/CIFS shares) by creating sparse disk images that contain Btrfs filesystems.

## Architecture

The network share backup system uses a multi-layered approach:

1. **SMB/CIFS Network Share** - Remote storage target
2. **Sparse Disk Image** - A large, sparse file stored on the network share
3. **Loop Device** - Maps the sparse file as a block device
4. **Btrfs Filesystem** - Created within the sparse file for snapshot storage

## Key Functions Analysis

### `prepare_external_backup_resources`

This function is responsible for setting up the complete backup infrastructure. It orchestrates the following stages:

#### Stage 1: Environment Setup
- **Purpose**: Establishes the backup context and host identification
- **Operations**:
  - Sets purpose identifier: `"butter-external-backup"`
  - Retrieves hostname for unique identification
  - Exits if hostname cannot be determined

#### Stage 2: SMB Mount Point Creation
- **Purpose**: Establishes access to the remote network share
- **Operations**:
  - Creates mount point: `/mnt/smb-share:purpose=butter-external-backup,server={server},share={share}`
  - Uses structured naming convention for easy identification
  - Handles authentication (username/password or guest access)
  - Mounts SMB share using CIFS with appropriate options

#### Stage 3: Sparse File Management
- **Purpose**: Creates or verifies the sparse disk image on the network share
- **Operations**:
  - Defines sparse file path: `{smb_location}/{hostname}.sparsefile`
  - Checks if sparse file already exists
  - If not exists, calls `create_sparsefile()` to:
    - Determine SMB share size using `df` command
    - Create sparse file sized to match share capacity
    - Format the sparse file with Btrfs filesystem

#### Stage 4: Loop Device Setup
- **Purpose**: Makes the sparse file accessible as a block device
- **Operations**:
  - Uses `losetup --show --find` to create loop device
  - Associates the sparse file with the loop device
  - Returns the loop device path for mounting

#### Stage 5: Backup Filesystem Mount
- **Purpose**: Makes the Btrfs filesystem available for snapshot operations
- **Operations**:
  - Creates mount point: `/mnt/butter-external-backups:purpose=butter-external-backup,sparsefile={hostname}.sparsefile`
  - Mounts the loop device to provide access to the Btrfs filesystem
  - System is now ready for backup operations

### `cleanup_external_backup_resources`

This function handles the orderly teardown of all backup resources, ensuring no resource leaks or mount issues. It operates in reverse order of setup:

#### Stage 1: Backup Filesystem Unmount
- **Purpose**: Safely disconnects the backup Btrfs filesystem
- **Operations**:
  - Unmounts the sparsefile mount point if mounted
  - Removes the sparsefile mount point directory
  - Ensures clean filesystem state

#### Stage 2: Loop Device Cleanup
- **Purpose**: Releases the loop device association
- **Operations**:
  - Detaches loop device using `losetup --detach`
  - Frees system resources
  - Note: There's a duplicate cleanup block in the current code (lines appear twice)

#### Stage 3: Sparse File Management
- **Purpose**: Removes sparse files when appropriate
- **Operations**:
  - Deletes newly created sparse files if operation failed
  - Preserves existing sparse files to maintain data
  - Only removes if the file was created in this session

#### Stage 4: SMB Share Cleanup
- **Purpose**: Cleanly disconnects from network share
- **Operations**:
  - Unmounts SMB share if it was mounted
  - Removes SMB mount point directory
  - Ensures no hanging network connections

## Supporting Functions

### `create_sparsefile`

Creates and formats the sparse disk image:

1. **Size Determination**: Uses `df -m --output=size` to get SMB share size
2. **Sparse File Creation**: Uses `dd` with `seek` parameter to create sparse file
3. **Btrfs Formatting**: Runs `mkfs.btrfs` on the sparse file

### `create_mount_point`

Utility function that safely creates mount point directories using `fs::create_dir_all`.

## Mount Point Naming Convention

The system uses structured mount point names for easy identification and management:

- **SMB Mount**: `/mnt/smb-share:purpose=butter-external-backup,server={server},share={share}`
- **Backup Mount**: `/mnt/butter-external-backups:purpose=butter-external-backup,sparsefile={hostname}.sparsefile`

This naming convention allows:
- Easy identification of butter-related mounts
- Tracking of which server/share is being used
- Unique identification per hostname
- Structured cleanup processes

## Error Handling Strategy

Both functions implement comprehensive error handling:

1. **Fail-Fast Approach**: Any failure triggers immediate cleanup and exit
2. **Resource Tracking**: Each stage tracks what resources were created
3. **Graduated Cleanup**: Cleanup function handles partial setups gracefully
4. **Error Propagation**: Detailed error messages help with debugging

## Current Implementation Status

### Completed Features
- SMB/CIFS mounting with authentication
- Sparse file creation and management
- Loop device setup and cleanup
- Btrfs filesystem creation
- Comprehensive error handling and cleanup
