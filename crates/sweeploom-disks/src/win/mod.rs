//! Windows backend. Frozen module list (Disks P0).
//!
//! The parsers inside are plain functions over bytes and compile on every OS, so their
//! tests run on every CI machine. Only the FFI calls are `cfg(windows)`.
//!
//! D1 owns `handle`, `layout`, `device`, `volumes`, `read`, `host`, `health`, `registry`,
//! `bitmap`, `bitlocker` and `backend`. D2 owns `elevate`, `pipe`, `ps`, `ps_scripts`,
//! `guard` and `runner`.

pub mod backend;
pub mod bitlocker;
pub mod bitmap;
pub mod device;
pub mod elevate;
pub mod guard;
pub mod handle;
pub mod health;
pub mod host;
pub mod layout;
pub mod pipe;
pub mod ps;
pub mod ps_scripts;
pub mod read;
pub mod realtek;
pub mod registry;
pub mod runner;
pub mod volumes;
