impl GpuRenderer {
    fn create_depth_state(
        device: ComPtr,
        enable: bool,
        write: bool,
        func: u32,
    ) -> Result<ComPtr, String> {
        let op = D3D11DepthStencilOpDesc {
            stencil_fail_op: 1,
            stencil_depth_fail_op: 1,
            stencil_pass_op: 1,
            stencil_func: D3D11_COMPARISON_ALWAYS,
        };
        let desc = D3D11DepthStencilDesc {
            depth_enable: i32::from(enable),
            depth_write_mask: u32::from(write),
            depth_func: func,
            stencil_enable: 0,
            stencil_read_mask: 0xFF,
            stencil_write_mask: 0xFF,
            front_face: op,
            back_face: op,
        };
        let create: unsafe extern "system" fn(ComPtr, *const D3D11DepthStencilDesc, *mut ComPtr) -> HResult =
            unsafe { std::mem::transmute(vtbl(device, 21)) };
        let mut out = null_mut();
        let hr = unsafe { create(device, &desc, &mut out) };
        if hr < 0 || out.is_null() {
            return Err(format!("CreateDepthStencilState failed: 0x{:08x}", hr as u32));
        }
        Ok(out)
    }

    fn rebuild_backbuffer_rtv(&mut self) -> Result<(), String> {
        unsafe {
            com_release(self.backbuffer_rtv);
            self.backbuffer_rtv = null_mut();
            let get_buf: unsafe extern "system" fn(ComPtr, u32, *const Guid, *mut ComPtr) -> HResult =
                std::mem::transmute(vtbl(self.swapchain, 9));
            let mut bb: ComPtr = null_mut();
            let hr = get_buf(self.swapchain, 0, &IID_ID3D11TEXTURE2D, &mut bb);
            if hr < 0 || bb.is_null() {
                return Err(format!("SwapChain::GetBuffer failed: 0x{:08x}", hr as u32));
            }
            let create_rtv: unsafe extern "system" fn(ComPtr, ComPtr, *const c_void, *mut ComPtr) -> HResult =
                std::mem::transmute(vtbl(self.device, 9));
            let hr = create_rtv(self.device, bb, null(), &mut self.backbuffer_rtv);
            com_release(bb);
            if hr < 0 || self.backbuffer_rtv.is_null() {
                return Err(format!("CreateRenderTargetView(backbuffer) failed: 0x{:08x}", hr as u32));
            }
        }
        Ok(())
    }

    fn sync_window_size(&mut self) -> Result<(), String> {
        if self.hwnd.is_null() || self.swapchain.is_null() {
            return Ok(());
        }
        let mut rc = Rect {
            left: 0,
            top: 0,
            right: self.backbuffer_w as i32,
            bottom: self.backbuffer_h as i32,
        };
        let (w, h) = unsafe {
            if GetClientRect(self.hwnd, &mut rc) != 0 && rc.right > rc.left && rc.bottom > rc.top {
                ((rc.right - rc.left) as u32, (rc.bottom - rc.top) as u32)
            } else {
                (self.backbuffer_w, self.backbuffer_h)
            }
        };
        if w == self.backbuffer_w && h == self.backbuffer_h {
            return Ok(());
        }
        unsafe {
            let om_set_rt: unsafe extern "system" fn(ComPtr, u32, *const ComPtr, ComPtr) =
                std::mem::transmute(vtbl(self.ctx, 33));
            om_set_rt(self.ctx, 0, null(), null_mut());
            com_release(self.backbuffer_rtv);
            self.backbuffer_rtv = null_mut();
            let resize: unsafe extern "system" fn(ComPtr, u32, u32, u32, u32, u32) -> HResult =
                std::mem::transmute(vtbl(self.swapchain, 13));
            let hr = resize(self.swapchain, 0, w, h, DXGI_FORMAT_UNKNOWN, 0);
            if hr < 0 {
                return Err(format!("SwapChain::ResizeBuffers failed: 0x{:08x}", hr as u32));
            }
        }
        self.backbuffer_w = w;
        self.backbuffer_h = h;
        self.rebuild_backbuffer_rtv()
    }

    unsafe fn query_msaa_quality(device: ComPtr, format: u32, count: u32) -> u32 {
        if count <= 1 {
            return 1;
        }
        // ID3D11Device::CheckMultisampleQualityLevels = vtable slot 30 (SDK d3d11.h).
        let check_msaa: unsafe extern "system" fn(ComPtr, u32, u32, *mut u32) -> HResult =
            std::mem::transmute(vtbl(device, 30));
        let mut levels = 0u32;
        if check_msaa(device, format, count, &mut levels) >= 0 {
            levels
        } else {
            0
        }
    }

    fn pick_supported_msaa(&self, requested: u32) -> u32 {
        let req = match requested {
            4.. => 4,
            2 | 3 => 2,
            _ => 1,
        };
        for &c in &[4u32, 2, 1] {
            if c > req {
                continue;
            }
            if c == 1 {
                return 1;
            }
            unsafe {
                let cq = Self::query_msaa_quality(self.device, DXGI_FORMAT_R8G8B8A8_UNORM, c);
                let dq = Self::query_msaa_quality(self.device, DXGI_FORMAT_D32_FLOAT, c);
                if cq > 0 && dq > 0 {
                    return c;
                }
            }
        }
        1
    }

    fn ensure_internal_targets(&mut self, w: u32, h: u32, requested_msaa: u32) -> Result<(), String> {
        let w = w.clamp(320, 3840);
        let h = h.clamp(240, 2160);
        let msaa = self.pick_supported_msaa(requested_msaa);
        if self.internal_w == w && self.internal_h == h && self.msaa_samples == msaa && !self.scene_rtv.is_null() {
            return Ok(());
        }
        unsafe {
            com_release(self.scene_srv);
            com_release(self.scene_rtv);
            com_release(self.scene_tex);
            com_release(self.scene_msaa_rtv);
            com_release(self.scene_msaa_tex);
            com_release(self.motion_srv);
            com_release(self.motion_rtv);
            com_release(self.motion_tex);
            com_release(self.depth_srv);
            com_release(self.depth_dsv);
            com_release(self.depth_tex);
            com_release(self.depth_msaa_dsv);
            com_release(self.depth_msaa_tex);
            self.scene_srv = null_mut();
            self.scene_rtv = null_mut();
            self.scene_tex = null_mut();
            self.scene_msaa_rtv = null_mut();
            self.scene_msaa_tex = null_mut();
            self.motion_srv = null_mut();
            self.motion_rtv = null_mut();
            self.motion_tex = null_mut();
            self.depth_srv = null_mut();
            self.depth_dsv = null_mut();
            self.depth_tex = null_mut();
            self.depth_msaa_dsv = null_mut();
            self.depth_msaa_tex = null_mut();

            let create_tex: unsafe extern "system" fn(
                ComPtr,
                *const D3D11Texture2dDesc,
                *const D3D11SubresourceData,
                *mut ComPtr,
            ) -> HResult = std::mem::transmute(vtbl(self.device, 5));
            let create_rtv: unsafe extern "system" fn(ComPtr, ComPtr, *const c_void, *mut ComPtr) -> HResult =
                std::mem::transmute(vtbl(self.device, 9));
            let create_srv: unsafe extern "system" fn(ComPtr, ComPtr, *const c_void, *mut ComPtr) -> HResult =
                std::mem::transmute(vtbl(self.device, 7));
            let create_dsv: unsafe extern "system" fn(ComPtr, ComPtr, *const c_void, *mut ComPtr) -> HResult =
                std::mem::transmute(vtbl(self.device, 10));

            let color_desc = D3D11Texture2dDesc {
                width: w,
                height: h,
                mip_levels: 1,
                array_size: 1,
                format: DXGI_FORMAT_R8G8B8A8_UNORM,
                sample_desc: DxgiSampleDesc { count: 1, quality: 0 },
                usage: D3D11_USAGE_DEFAULT,
                bind_flags: D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE,
                cpu_access_flags: 0,
                misc_flags: 0,
            };
            let hr = create_tex(self.device, &color_desc, null(), &mut self.scene_tex);
            if hr < 0 {
                return Err(format!("CreateTexture2D(scene) failed: 0x{:08x}", hr as u32));
            }
            if create_rtv(self.device, self.scene_tex, null(), &mut self.scene_rtv) < 0 {
                return Err("CreateRenderTargetView(scene) failed".to_owned());
            }
            if create_srv(self.device, self.scene_tex, null(), &mut self.scene_srv) < 0 {
                return Err("CreateShaderResourceView(scene) failed".to_owned());
            }

            let depth_desc = D3D11Texture2dDesc {
                width: w,
                height: h,
                mip_levels: 1,
                array_size: 1,
                format: DXGI_FORMAT_R32_TYPELESS,
                sample_desc: DxgiSampleDesc { count: 1, quality: 0 },
                usage: D3D11_USAGE_DEFAULT,
                bind_flags: D3D11_BIND_DEPTH_STENCIL | D3D11_BIND_SHADER_RESOURCE,
                cpu_access_flags: 0,
                misc_flags: 0,
            };
            let hr = create_tex(self.device, &depth_desc, null(), &mut self.depth_tex);
            if hr < 0 {
                return Err(format!("CreateTexture2D(depth) failed: 0x{:08x}", hr as u32));
            }
            let dsv_desc = D3D11DepthStencilViewDesc {
                format: DXGI_FORMAT_D32_FLOAT,
                view_dimension: D3D11_DSV_DIMENSION_TEXTURE2D,
                flags: 0,
                mip_slice: 0,
            };
            if create_dsv(self.device, self.depth_tex, &dsv_desc as *const _ as *const c_void, &mut self.depth_dsv) < 0 {
                return Err("CreateDepthStencilView(depth) failed".to_owned());
            }
            let depth_srv_desc = D3D11ShaderResourceViewDesc {
                format: DXGI_FORMAT_R32_FLOAT,
                view_dimension: D3D11_SRV_DIMENSION_TEXTURE2D,
                most_detailed_mip: 0,
                mip_levels: 1,
            };
            if create_srv(self.device, self.depth_tex, &depth_srv_desc as *const _ as *const c_void, &mut self.depth_srv) < 0 {
                return Err("CreateShaderResourceView(depth) failed".to_owned());
            }

            let motion_desc = D3D11Texture2dDesc {
                width: w,
                height: h,
                mip_levels: 1,
                array_size: 1,
                format: DXGI_FORMAT_R16G16_FLOAT,
                sample_desc: DxgiSampleDesc { count: 1, quality: 0 },
                usage: D3D11_USAGE_DEFAULT,
                bind_flags: D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE,
                cpu_access_flags: 0,
                misc_flags: 0,
            };
            if create_tex(self.device, &motion_desc, null(), &mut self.motion_tex) >= 0 {
                let _ = create_rtv(self.device, self.motion_tex, null(), &mut self.motion_rtv);
                let _ = create_srv(self.device, self.motion_tex, null(), &mut self.motion_srv);
            }

            if msaa > 1 {
                let msaa_color_desc = D3D11Texture2dDesc {
                    sample_desc: DxgiSampleDesc { count: msaa, quality: 0 },
                    bind_flags: D3D11_BIND_RENDER_TARGET,
                    ..color_desc
                };
                if create_tex(self.device, &msaa_color_desc, null(), &mut self.scene_msaa_tex) < 0
                    || create_rtv(self.device, self.scene_msaa_tex, null(), &mut self.scene_msaa_rtv) < 0
                {
                    com_release(self.scene_msaa_rtv);
                    com_release(self.scene_msaa_tex);
                    self.scene_msaa_rtv = null_mut();
                    self.scene_msaa_tex = null_mut();
                    self.msaa_samples = 1;
                    self.internal_w = w;
                    self.internal_h = h;
                    return Ok(());
                }
                let msaa_depth_desc = D3D11Texture2dDesc {
                    format: DXGI_FORMAT_D32_FLOAT,
                    bind_flags: D3D11_BIND_DEPTH_STENCIL,
                    sample_desc: DxgiSampleDesc { count: msaa, quality: 0 },
                    ..depth_desc
                };
                if create_tex(self.device, &msaa_depth_desc, null(), &mut self.depth_msaa_tex) < 0
                    || create_dsv(self.device, self.depth_msaa_tex, null(), &mut self.depth_msaa_dsv) < 0
                {
                    com_release(self.scene_msaa_rtv);
                    com_release(self.scene_msaa_tex);
                    com_release(self.depth_msaa_dsv);
                    com_release(self.depth_msaa_tex);
                    self.scene_msaa_rtv = null_mut();
                    self.scene_msaa_tex = null_mut();
                    self.depth_msaa_dsv = null_mut();
                    self.depth_msaa_tex = null_mut();
                    self.msaa_samples = 1;
                    self.internal_w = w;
                    self.internal_h = h;
                    return Ok(());
                }
            }
        }
        self.msaa_samples = msaa;
        self.internal_w = w;
        self.internal_h = h;
        Ok(())
    }

    fn ensure_dynamic_tex(
        device: ComPtr,
        tex: &mut ComPtr,
        srv: &mut ComPtr,
        cur_w: &mut u32,
        cur_h: &mut u32,
        w: u32,
        h: u32,
    ) -> Result<(), String> {
        if *cur_w == w && *cur_h == h && !tex.is_null() {
            return Ok(());
        }
        unsafe {
            com_release(*srv);
            com_release(*tex);
            *srv = null_mut();
            *tex = null_mut();
            let create_tex: unsafe extern "system" fn(
                ComPtr,
                *const D3D11Texture2dDesc,
                *const D3D11SubresourceData,
                *mut ComPtr,
            ) -> HResult = std::mem::transmute(vtbl(device, 5));
            let create_srv: unsafe extern "system" fn(ComPtr, ComPtr, *const c_void, *mut ComPtr) -> HResult =
                std::mem::transmute(vtbl(device, 7));
            let desc = D3D11Texture2dDesc {
                width: w,
                height: h,
                mip_levels: 1,
                array_size: 1,
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                sample_desc: DxgiSampleDesc { count: 1, quality: 0 },
                usage: D3D11_USAGE_DYNAMIC,
                bind_flags: D3D11_BIND_SHADER_RESOURCE,
                cpu_access_flags: D3D11_CPU_ACCESS_WRITE,
                misc_flags: 0,
            };
            if create_tex(device, &desc, null(), tex) < 0 {
                return Err("CreateTexture2D(dynamic) failed".to_owned());
            }
            if create_srv(device, *tex, null(), srv) < 0 {
                return Err("CreateShaderResourceView(dynamic) failed".to_owned());
            }
        }
        *cur_w = w;
        *cur_h = h;
        Ok(())
    }

    fn upload_argb_texture(ctx: ComPtr, tex: ComPtr, pixels: &[u32], w: u32, h: u32, force_opaque: bool) {
        unsafe {
            let map: unsafe extern "system" fn(
                ComPtr,
                ComPtr,
                u32,
                u32,
                u32,
                *mut D3D11MappedSubresource,
            ) -> HResult = std::mem::transmute(vtbl(ctx, 14));
            let unmap: unsafe extern "system" fn(ComPtr, ComPtr, u32) =
                std::mem::transmute(vtbl(ctx, 15));
            let mut mapped = D3D11MappedSubresource {
                data: null_mut(),
                row_pitch: 0,
                depth_pitch: 0,
            };
            if map(ctx, tex, 0, D3D11_MAP_WRITE_DISCARD, 0, &mut mapped) < 0 || mapped.data.is_null() {
                return;
            }
            let w_usize = w as usize;
            let h_usize = h as usize;
            for y in 0..h_usize {
                let row_dst = (mapped.data as *mut u8).add(y * mapped.row_pitch as usize) as *mut u32;
                let src_start = y * w_usize;
                if src_start + w_usize <= pixels.len() {
                    if force_opaque {
                        for x in 0..w_usize {
                            *row_dst.add(x) = pixels[src_start + x] | 0xFF00_0000;
                        }
                    } else {
                        std::ptr::copy_nonoverlapping(pixels.as_ptr().add(src_start), row_dst, w_usize);
                    }
                }
            }
            unmap(ctx, tex, 0);
        }
    }

    fn write_cb<T: Copy>(&self, cb: ComPtr, value: &T) {
        unsafe {
            let map: unsafe extern "system" fn(
                ComPtr,
                ComPtr,
                u32,
                u32,
                u32,
                *mut D3D11MappedSubresource,
            ) -> HResult = std::mem::transmute(vtbl(self.ctx, 14));
            let unmap: unsafe extern "system" fn(ComPtr, ComPtr, u32) =
                std::mem::transmute(vtbl(self.ctx, 15));
            let mut mapped = D3D11MappedSubresource {
                data: null_mut(),
                row_pitch: 0,
                depth_pitch: 0,
            };
            if map(self.ctx, cb, 0, D3D11_MAP_WRITE_DISCARD, 0, &mut mapped) >= 0 && !mapped.data.is_null() {
                std::ptr::copy_nonoverlapping(value as *const T as *const u8, mapped.data as *mut u8, std::mem::size_of::<T>());
                unmap(self.ctx, cb, 0);
            }
        }
    }

    fn ensure_vertex_buffer(&mut self, vertices: &[GpuVertex]) -> Result<(), String> {
        if vertices.is_empty() {
            return Ok(());
        }
        if vertices.len() > self.vb_capacity_verts {
            unsafe { com_release(self.vb) };
            self.vb = null_mut();
            let cap = vertices.len().next_power_of_two().max(4096);
            self.vb = Self::create_buffer(
                self.device,
                (cap * std::mem::size_of::<GpuVertex>()) as u32,
                D3D11_USAGE_DYNAMIC,
                D3D11_BIND_VERTEX_BUFFER,
                D3D11_CPU_ACCESS_WRITE,
            )?;
            self.vb_capacity_verts = cap;
        }
        unsafe {
            let map: unsafe extern "system" fn(
                ComPtr,
                ComPtr,
                u32,
                u32,
                u32,
                *mut D3D11MappedSubresource,
            ) -> HResult = std::mem::transmute(vtbl(self.ctx, 14));
            let unmap: unsafe extern "system" fn(ComPtr, ComPtr, u32) =
                std::mem::transmute(vtbl(self.ctx, 15));
            let mut mapped = D3D11MappedSubresource {
                data: null_mut(),
                row_pitch: 0,
                depth_pitch: 0,
            };
            let hr = map(self.ctx, self.vb, 0, D3D11_MAP_WRITE_DISCARD, 0, &mut mapped);
            if hr < 0 || mapped.data.is_null() {
                return Err(format!("Map(VB) failed: 0x{:08x}", hr as u32));
            }
            std::ptr::copy_nonoverlapping(
                vertices.as_ptr() as *const u8,
                mapped.data as *mut u8,
                vertices.len() * std::mem::size_of::<GpuVertex>(),
            );
            unmap(self.ctx, self.vb, 0);
        }
        Ok(())
    }

}
