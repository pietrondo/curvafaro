# Dreamcast Recompilation Reference

Use this note as a symptom-first map for future Sega GT recompilation debugging. The most useful immediate lead for the current black capture is to check the display blanking state and the bytes actually selected for scanout; the available checkpoint does not establish a root cause.

## Quick take

- Treat “rendered into a PVR framebuffer” and “displayed by scanout” as separate milestones. Blue Stinger’s runtime publishes a display frame at guest VBlank and handles host presentation separately.
- In `segagt-2`, `display_frame` reads `FB_DISPLAY_CFG`, `FB_DISPLAY_SIZE`, and `FB_DISPLAY_ADDR1`, then reads guest VRAM. It returns `None` when config bit 0 is clear, but does not check `VO_CONTROL` blanking.
- The captured 640×480 frame at 1.62B was all black while `FB_DISPLAY_CFG=0x00800005` (bit 0 set). The framebuffer bytes and `VO_CONTROL` value at that checkpoint have not been examined. A blanking or scanout-state mismatch is therefore a hypothesis, not a confirmed cause.

## Verified project map

| Project | Evidence-backed reference |
|---|---|
| Blue Stinger | Static SH-4-to-C++ recompilation with separate tool, runtime, and game layers; incremental comparison against the original in Flycast. Its scanout function reads framebuffer registers, handles interlace, and outputs black when framebuffer read is disabled or `VO_CONTROL` blanking is set. Guest VBlank notification and frame read/presentation are separate interfaces. [Project](https://github.com/DCRecomp/BlueStingerRecomp) · [PVR video source](https://raw.githubusercontent.com/DCRecomp/BlueStingerRecomp/master/runtime/pvr/pvr_video.cpp) · [header](https://raw.githubusercontent.com/DCRecomp/BlueStingerRecomp/master/runtime/pvr/pvr_video.h) |
| Crazy Taxi 2 / CAB2 | README and changelog report a playable game and 99.8% of 2,865 functions translated. The project documents F5–F7 diagnostic toggles and F12 frame dumps/replay. It records texture-format/filter issues, trace-and-replay PVR renderer debugging, missed AICA key-ons from 32-bit writes, and a DSP reverb register decoding bug. [Repository](https://github.com/Thiago86/CAB2) · [changelog](https://github.com/Thiago86/CAB2/blob/main/docs/CHANGELOG.md) |
| Street Fighter Alpha 3 | SH-4-to-C with native runtime and Vulkan rendering; documents exact region/revision/boot hash, executable and 111 character overlays, SDL3 input/audio, and setup validation before compilation. [Repository](https://github.com/irnutsmurt/Street-Alpha-3-Dreamcast-Recomp) |
| dreamcomp | Framework layers include disc tooling, translator, runtime (Holly/PVR2 TA/SPG, AICA/ARM7, GD-ROM, Maple), Vulkan renderer, and port hooks. Its docs emphasize determinism, reports/screenshots, and pinned engine changes. [Repository](https://github.com/danielgomesvieira2000/dreamcomp) · [architecture](https://github.com/danielgomesvieira2000/dreamcomp/blob/main/docs/ARCHITECTURE.md) · [porting guide](https://github.com/danielgomesvieira2000/dreamcomp/blob/main/docs/PORTING-GUIDE.md) · [playbook](https://github.com/danielgomesvieira2000/dreamcomp/blob/main/docs/playbook/README.md) |
| Other catalog examples | Frame Gride is described as dreamcomp-based, native SH-4/Vulkan, with render scaling and modem bypass ([page](https://recomplauncher.com/game/frame-gride-recomp)); Project Justice as SH-4-to-C++/Vulkan ([page](https://recomplauncher.com/game/projectjusticerecomp)); Spawn as dreamcomp ([page](https://recomplauncher.com/game/spawn-demon-recomp)); STILLBLEED/Illbleed ([page](https://recomplauncher.com/game/stillbleed)); Yuki no Hi/D2 ([page](https://recomplauncher.com/game/yuki-no-hi)); and E-R/Power Stone 1 & 2 ([page](https://recomplauncher.com/game/energy-rocks)). These are catalog leads, not equivalent evidence of implementation maturity. |

The RecompLauncher catalog mixes platforms. Sega GT Online is an Original Xbox entry, not a Dreamcast reference ([page](https://recomplauncher.com/game/sega-gt-online-recomp)); Skies of Arcadia Legends is GameCube, not Dreamcast ([repository](https://github.com/ogdanimal/SkiesOfArcadiaLegends-Recomp)). Verify platform and target before borrowing a project as a technical analogue. Other relevant Dreamcast catalog entries include [Blue Stinger](https://recomplauncher.com/game/bluestingerrecomp), [Crazy Taxi 2](https://recomplauncher.com/game/cab2), and [SFA3](https://recomplauncher.com/game/street-alpha-3-dreamcast-recomp).

## Reusable debugging methods

1. **Record target identity first.** Preserve product, region/revision, boot hash, SDK/overlay facts, and the exact runtime/build checkpoint. Do not compare unlike revisions as if they were the same target.
2. **Close translation and mapping gaps.** The dreamcomp porting guide recommends iterating reports until untranslated targets and unmapped accesses are zero; inspect PVR renders, AICA key-ons, GD-ROM sectors, and Maple polls.
3. **Capture the whole path.** Record guest writes and register snapshots, framebuffer contents, guest VBlank publication, and host presentation. A successful render does not prove a visible scanout.
4. **Use differential and replay evidence.** Blue Stinger compares incrementally with Flycast; CAB2 documents trace plus dump/replay for renderer issues. Keep a reproducible capture tied to its exact checkpoint.
5. **Keep symptom-specific traps in view.** The dreamcomp playbook calls out AICA key-on handling for 32-bit channel writes, copied VBR exception stubs needing RAM relocations, and interpreter-versus-translator differential issues.

## Transferable workflow: automated AOT entry discovery

CAB2's [`tools/discover.py`](https://github.com/Thiago86/CAB2/blob/main/tools/discover.py) automates a useful loop: rebuild, boot, parse the runtime's missing-function address, add a valid entry, and repeat. It also accounts for nearby eight-byte jump stubs so a stub and its target are not accidentally treated as unrelated functions. This repository does not yet automate that loop.

For Sega GT, keep each discovered entry tied to the exact PAL `1ST_READ.BIN` hash and address space. Confirm the runtime PC against same-disc code: a caller's literal load, a valid entry, or a contiguous branch-dispatch table. Preserve the observed checkpoint and stop reason. For P2, prefer an exact generated P2 entry; use the corresponding P1 alias only when the exact P2 entry is absent. This keeps PC-relative code in the address space where it was found and makes each next translation step auditable.

## Disc container and game revision are separate checks

RecompLauncher examples show why accepting an extension does not establish game compatibility. The [Blue Stinger listing](https://recomplauncher.com/game/bluestingerrecomp) describes support for several containers, including GDI, CUE, CHD, and CDI. The [Ms Pac-Man listing](https://recomplauncher.com/game/mspacman-recomp) accepts CHD, GDI, and CUE while requiring the exact US T1404N revision. These are project-specific policies, not universal format guarantees.

For Sega GT, validate the extracted `1ST_READ.BIN` identity and relevant disc contents rather than inferring compatibility from `.nrg`, `.cdi`, `.gdi`, or another suffix. A future format adapter should prove that the contained program and required files match the supported revision before reusing its AOT manifest.

## Immediate `segagt-2` application: black-frame hypothesis

At the same capture checkpoint, inspect:

- `FB_DISPLAY_CFG`, `FB_DISPLAY_SIZE`, and `FB_DISPLAY_ADDR1`, including computed base, stride, pixel format, and dimensions;
- the selected guest VRAM range and a small set of decoded pixels, checking whether the bytes themselves are black or the decoder is reading the wrong range/format;
- `VO_CONTROL` at `0xA05F_80E8`, especially its blanking bit (bit 3 per the Blue Stinger implementation);
- guest VBlank/display publication separately from host presentation.

The current local gate only checks bit 0 of `FB_DISPLAY_CFG`; the observed value `0x00800005` passes that gate. At the 1.62B checkpoint, `VO_CONTROL` was `0x00160000` (bit 3 clear), the selected address was `0x00200000`, and the saved 640x480 RGB565 frame was entirely black. The first 64 raw VRAM bytes at the mapped scanout base (`0xA4400000`) and the sampled offsets `0xA4400A00` and `0xA4413C00` were zero. This rules out the documented bit-3 blanking condition at this checkpoint, but the sparse samples do not establish that the entire selected buffer is zero or that address/stride/format are correct. Follow producer writes and buffer flips before changing display code.

Separate format caveat: local `display_frame` treats format 2 as one 32-bit pixel per word, while Blue Stinger treats format 2 as packed 24-bit RGB. The observed `0x00800005` selects format 1 (RGB565), so this mismatch does not explain that specific capture; verify format semantics before relying on format-2 output elsewhere.

## Evidence limits and source links

The project descriptions above are limited to the linked project pages, repositories, and documents supplied for this memo. Catalog presence is not independent validation of a port. The local code facts refer to `src/dc/pvr2.rs`; the checkpoint observations are recorded in `target/sg93-vo-1620.log` and the image `target/sg93-vo-1620.png` (generated artifacts, not tracked). Sparse VRAM samples do not prove the full framebuffer contents. Recheck upstream docs and local code when using this note later, and keep observation, inference, and unknowns distinct.

## Native AOT checkpoint: 7.72B instructions (2026-12-28)

The local launcher `--prepare` completed and produced a stamped native executable from the configured Sega GT image. A diagnostic run with `--boot 7720000000 --native` completed successfully with:

- 7,720,000,022 guest instructions, PC `0x8c1945be`, video frame 1933, and no stopped reason;
- `ta_dma=6`, 12 TA packets, one `STARTRENDER`, and a final TA render of 2 polygons, 0 triangles, 0 textures, and 0 bad parameters;
- no original frame presented (`display_frame` returned `None`).

At this checkpoint `FB_R_CTRL` (`0xA05F8044`) was written twice from observed PC `0x8c1a8344`: first `0x00800000`, then `0x00800004`. The final value has bit 0 clear, which makes the current `display_frame` gate return `None`; the visible window therefore draws the diagnostic fallback in `src/view.rs`. This is a confirmed presentation-boundary cause for the fallback screen, but it does not explain why the guest leaves scanout disabled or why the TA stream yields no triangles. The 1.62B checkpoint above had `FB_R_CTRL=0x00800005`, so display state differs across checkpoints.

Do not treat the standalone `--play` practice HUD as Sega GT gameplay. The next investigation must trace the guest code that writes `FB_R_CTRL`, the framebuffer producer/buffer flip, and the 12-packet TA stream before changing the display gate. The raw local probe log is `%APPDATA%\curvafaro\cache\native-build\boot-display-registers-7720m.log`; it is not a distributable game artifact.

For malformed image safety, `Disc::read_at` now rejects in-memory extents over 256 MiB and checks the requested final sector against the image length before allocating. ISO traversal caps total directory data at 64 MiB and entries at 16,384; the audit also refuses images with more than 1 GiB of declared file contents before extraction or hashing. The standalone audit binary compiled successfully with these guards (`cargo build --release --bin disc-audit --locked --offline`); `inspect` completed on the configured Sega GT image with 119 entries.
