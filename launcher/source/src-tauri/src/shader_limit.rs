//! Per-process core limits for the standalone shader task only.
//!
//! Windows enumerates one mask per physical core. Keep both SMT siblings
//! together, and never extend a process's original affinity. The runtime's
//! automatic worker/VRAM limits (including the AMD cap) stay in effect.
//! An explicit --jobs value would override those limits and cannot be
//! changed partway through discovery, translation and pipeline compilation.

use anyhow::{Context, Result, ensure};
use serde::Serialize;
use std::{fs, path::Path, process::Child};

const FILE: &str = "shader-cores.txt";

#[derive(Serialize, Debug, PartialEq)]
pub(crate) struct Status {
    total: usize,
    cores: usize,
}

#[tauri::command]
pub(crate) fn shader_cpu_limit(
    state: tauri::State<'_, crate::Launcher>,
    cores: Option<usize>,
) -> crate::Reply<Status> {
    crate::reply(state.runner.shader_cores(&state.base, cores))
}

#[derive(Default)]
pub(crate) struct Plan {
    // Sorted high-to-low to leave the lowest-numbered cores to Windows
    // and other work when a smaller selection is requested.
    masks: Vec<usize>,
}

impl Plan {
    fn restricted(cores: impl Iterator<Item = usize>, allowed: usize) -> Result<Self> {
        let mut seen = 0;
        let mut masks = Vec::new();
        for raw in cores {
            let mask = raw & allowed;
            if mask == 0 {
                continue;
            }
            ensure!(seen & mask == 0, "Overlapping physical CPU cores");
            masks.push(mask);
            seen |= mask;
        }
        ensure!(allowed != 0 && seen == allowed, "Incomplete CPU information");
        masks.sort_unstable_by_key(|m| std::cmp::Reverse(m.trailing_zeros()));
        Ok(Self { masks })
    }

    fn selection(&self, base: &Path) -> usize {
        let total = self.masks.len();
        fs::read_to_string(base.join(FILE))
            .ok()
            .and_then(|s| s.trim().parse::<usize>().ok())
            .filter(|n| (1..=total).contains(n))
            .unwrap_or(total)
    }

    fn mask(&self, n: usize) -> Result<usize> {
        ensure!(
            (1..=self.masks.len()).contains(&n),
            "Choose an available CPU core count."
        );
        Ok(self.masks[..n].iter().fold(0, |acc, m| acc | m))
    }

    /// Capture the original mask once per child, including compatibility retries.
    pub(crate) fn attach(base: &Path, child: &Child) -> Result<Self> {
        let initial = platform::plan(None).unwrap_or_default();
        let selected = initial.selection(base);
        if selected == 0 {
            return Ok(initial);
        }
        let plan = match platform::plan(Some(child)) {
            Ok(plan) => plan,
            // Unrestricted preparation can continue under normal Windows
            // scheduling even if this particular child's affinity is hidden.
            Err(_) if selected == initial.masks.len() => return Ok(Self::default()),
            Err(e) => return Err(e.context("Reading the shader process CPU affinity")),
        };
        // A job object or host policy may further restrict a child. Never
        // widen it to match the parent, even when selecting All.
        let cap = if selected == initial.masks.len() {
            plan.masks.len()
        } else {
            selected.min(plan.masks.len())
        };
        if cap < plan.masks.len() {
            platform::apply(child, plan.mask(cap)?)?;
        }
        Ok(plan)
    }

    pub(crate) fn summary(&self, base: &Path) -> String {
        if self.masks.is_empty() {
            return "Shader CPU control unavailable on this system. Using system scheduling.".into();
        }
        format!(
            "Shader preparation CPU limit: {} of {} physical cores",
            self.selection(base),
            self.masks.len()
        )
    }
}

/// Called under Runner's active lock. A PID, process handle, affinity mask,
/// file path or arbitrary executable can never be supplied by the webview.
pub(crate) fn configure(
    base: &Path,
    requested: Option<usize>,
    running: Option<(&Child, &Plan)>,
) -> Result<Status> {
    let idle;
    let plan = match running {
        Some((_, plan)) => plan,
        None => {
            idle = platform::plan(None).unwrap_or_default();
            &idle
        }
    };
    let total = plan.masks.len();
    let current = plan.selection(base);
    let Some(cores) = requested else {
        return Ok(Status {
            total,
            cores: current,
        });
    };
    let mask = plan.mask(cores)?;
    if let Some((child, _)) = running {
        platform::apply(child, mask)?;
    }
    let value = if cores == total {
        "all".into()
    } else {
        cores.to_string()
    };
    if let Err(error) = crate::settings::atomic_write(&base.join(FILE), value.as_bytes()) {
        if let Some((child, _)) = running {
            platform::apply(child, plan.mask(current)?)
                .context("Could not restore the previous shader CPU limit")?;
        }
        return Err(error.context("Saving the shader CPU limit"));
    }
    Ok(Status { total, cores })
}

#[cfg(windows)]
mod platform {
    use super::*;
    use std::os::windows::io::{AsRawHandle, RawHandle};
    use windows::Win32::System::SystemInformation::{
        GetLogicalProcessorInformation, RelationProcessorCore, SYSTEM_LOGICAL_PROCESSOR_INFORMATION,
    };

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetActiveProcessorGroupCount() -> u16;
        fn GetCurrentProcess() -> RawHandle;
        fn GetProcessAffinityMask(
            process: RawHandle,
            process_mask: *mut usize,
            system_mask: *mut usize,
        ) -> i32;
        fn SetProcessAffinityMask(process: RawHandle, mask: usize) -> i32;
    }

    pub(super) fn allowed(child: Option<&Child>) -> Result<usize> {
        // SAFETY: the child handle is borrowed for the call. GetCurrentProcess
        // returns a pseudo-handle and both outputs point to writable usize values.
        let mut process = 0;
        let mut system = 0;
        let ok = unsafe {
            let handle = child.map_or_else(|| GetCurrentProcess(), AsRawHandle::as_raw_handle);
            GetProcessAffinityMask(handle, &mut process, &mut system)
        };
        if ok == 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        Ok(process & system)
    }

    pub(super) fn plan(child: Option<&Child>) -> Result<Plan> {
        // One affinity mask is meaningful only within one processor group.
        // SAFETY: group count has no arguments or pointer preconditions.
        ensure!(
            unsafe { GetActiveProcessorGroupCount() } == 1,
            "Multiple CPU groups"
        );
        let stride = std::mem::size_of::<SYSTEM_LOGICAL_PROCESSOR_INFORMATION>();
        let mut bytes = 0u32;
        // SAFETY: the null-buffer query returns the required length in bytes.
        let _ = unsafe { GetLogicalProcessorInformation(None, &mut bytes) };
        ensure!(
            bytes > 0 && bytes <= 1024 * 1024 && (bytes as usize) % stride == 0,
            "Unknown CPU topology"
        );
        let mut rows = vec![SYSTEM_LOGICAL_PROCESSOR_INFORMATION::default(); bytes as usize / stride];
        // SAFETY: rows is correctly aligned and has space for the exact byte
        // count passed in. A concurrent topology change fails the call safely.
        unsafe { GetLogicalProcessorInformation(Some(rows.as_mut_ptr()), &mut bytes)? };
        rows.truncate(bytes as usize / stride);
        let cores = rows
            .iter()
            .filter(|row| row.Relationship == RelationProcessorCore)
            .map(|row| row.ProcessorMask);
        Plan::restricted(cores, allowed(child)?)
    }

    pub(super) fn apply(child: &Child, mask: usize) -> Result<()> {
        // SAFETY: use a borrowed handle to this launcher's owned shader
        // process. Windows validates the non-zero affinity on each change.
        if unsafe { SetProcessAffinityMask(child.as_raw_handle(), mask) } == 0 {
            return Err(std::io::Error::last_os_error())
                .context("Windows rejected the shader CPU limit");
        }
        Ok(())
    }
}

#[cfg(not(windows))]
mod platform {
    use super::*;
    pub(super) fn plan(_: Option<&Child>) -> Result<Plan> {
        Ok(Plan::default())
    }
    pub(super) fn apply(_: &Child, _: usize) -> Result<()> {
        anyhow::bail!("CPU affinity requires Windows")
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smt_siblings_stay_together_on_interleaved_processors() {
        let plan = Plan::restricted([0x44, 0x11, 0x88, 0x22].into_iter(), 0xff).unwrap();
        assert_eq!(plan.mask(1).unwrap(), 0x88);
        assert_eq!(plan.mask(2).unwrap(), 0xcc);
        assert_eq!(plan.mask(4).unwrap(), 0xff);
        assert!(plan.mask(0).is_err());
        assert!(plan.mask(5).is_err());
    }

    #[test]
    fn mixed_core_types_respect_preexisting_cpu_restrictions() {
        let plan = Plan::restricted([0x03, 0x0c, 0x10, 0x20].into_iter(), 0x2a).unwrap();
        assert_eq!(plan.mask(1).unwrap(), 0x20);
        assert_eq!(plan.mask(2).unwrap(), 0x28);
        assert_eq!(plan.mask(3).unwrap(), 0x2a);
        assert!(plan.mask(4).is_err());
        assert!(Plan::restricted([1, 2].into_iter(), 0).is_err());
        assert!(Plan::restricted([1, 2].into_iter(), 7).is_err());
        assert!(Plan::restricted([1, 3].into_iter(), 3).is_err());
    }

    #[test]
    fn stale_or_invalid_preferences_fall_back_to_full_affinity() {
        let dir = tempfile::tempdir().unwrap();
        let plan = Plan::restricted([1, 2, 4].into_iter(), 7).unwrap();
        assert_eq!(plan.selection(dir.path()), 3);
        for value in ["0", "4", "-1", "", "all", "bad"] {
            fs::write(dir.path().join(FILE), value).unwrap();
            assert_eq!(plan.selection(dir.path()), 3);
        }
        fs::write(dir.path().join(FILE), " 2\n").unwrap();
        assert_eq!(plan.selection(dir.path()), 2);
    }

    #[cfg(windows)]
    #[test]
    fn physical_limit_changes_on_owned_child() {
        use std::os::windows::process::CommandExt;
        use std::process::{Command, Stdio};

        const CHILD: &str = "ASTRAL_TEST_SHADER_CHILD";
        if std::env::var_os(CHILD).is_some() {
            std::thread::sleep(std::time::Duration::from_secs(10));
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path();
        let initial = configure(base, None, None).unwrap();
        if initial.total < 2 {
            assert!(configure(base, Some(2), None).is_err());
            return;
        }
        let parent_mask = platform::allowed(None).unwrap();
        let cap = initial.total / 2;
        configure(base, Some(cap), None).unwrap();
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "shader_limit::tests::physical_limit_changes_on_owned_child"])
            .env(CHILD, "1")
            .creation_flags(0x08000000) // CREATE_NO_WINDOW
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();

        let result = (|| -> Result<()> {
            let original = platform::allowed(Some(&child))?;
            let plan = Plan::attach(base, &child)?;
            assert_eq!(platform::allowed(Some(&child))?, plan.mask(cap)?);
            assert_eq!(platform::plan(Some(&child))?.masks.len(), cap);
            let live = Some((&child, &plan));
            configure(base, Some(1), live)?;
            assert_eq!(platform::plan(Some(&child))?.masks.len(), 1);
            assert_eq!(configure(base, None, live)?.cores, 1);
            assert!(configure(base, Some(0), live).is_err());
            assert_eq!(platform::allowed(Some(&child))?, plan.mask(1)?);
            assert_eq!(platform::allowed(None)?, parent_mask);
            configure(base, Some(initial.total), live)?;
            assert_eq!(platform::allowed(Some(&child))?, original);
            assert_eq!(configure(base, None, None)?, initial);
            // Simulate an unwritable preferences file. Roll back the live mask.
            fs::remove_file(base.join(FILE))?;
            fs::create_dir(base.join(FILE))?;
            assert!(configure(base, Some(1), live).is_err());
            assert_eq!(platform::allowed(Some(&child))?, original);
            assert_eq!(platform::allowed(None)?, parent_mask);
            eprintln!("Verified {} -> {cap} -> 1 -> {} physical cores", initial.total, initial.total);
            Ok(())
        })();
        let _ = child.kill();
        let _ = child.wait();
        result.unwrap();
    }
}

