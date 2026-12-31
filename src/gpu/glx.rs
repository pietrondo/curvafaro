//! Zero-dependency Linux OpenGL/GLX hardware GPU backend (PRV2 3D + upscaling).
//!
//! Dynamically loads `libGL.so.1` and `libX11.so.6` with `dlopen` so offline
//! local AOT builds keep zero external crates and no link-time GL headers.

#![allow(non_snake_case, non_camel_case_types, dead_code)]

include!("glx_part_01.rs");
include!("glx_part_02.rs");
include!("glx_part_03.rs");
include!("glx_part_04.rs");
include!("glx_part_05.rs");
include!("glx_part_06.rs");
