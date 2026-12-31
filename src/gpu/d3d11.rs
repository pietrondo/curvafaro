//! Native Windows Direct3D 11 hardware GPU 3D PVR2 renderer & upscaling backend.
//!
//! Zero external crate dependencies: binds directly to Windows `d3d11.dll`,
//! `dxgi.dll`, and `d3dcompiler_47.dll` via Win32 COM vtables so offline local
//! AOT builds (`--locked --offline`) remain self-contained while rendering on
//! NVIDIA GeForce, AMD Radeon, and Intel GPUs up to 4K internal resolution.

#![allow(non_snake_case, non_camel_case_types, dead_code)]

include!("d3d11_part_01.rs");
include!("d3d11_part_02.rs");
include!("d3d11_part_03.rs");
include!("d3d11_part_04.rs");
include!("d3d11_part_05.rs");
include!("d3d11_part_06.rs");
include!("d3d11_part_07.rs");
include!("d3d11_part_08.rs");
