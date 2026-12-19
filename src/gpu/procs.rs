//! Processes on the GPUs: NVML's compute, MPS and graphics lists merged by
//! PID, named from `/proc/<pid>/comm`.

use std::fs;

/// What a process uses the GPU for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProcKind {
    /// CUDA or MPS compute.
    Compute,
    /// Graphics.
    Graphics,
    /// Both.
    Both,
}

impl ProcKind {
    /// `C`, `G` or `C+G`, as `nvidia-smi` prints it.
    pub fn code(self) -> &'static str {
        match self {
            ProcKind::Compute => "C",
            ProcKind::Graphics => "G",
            ProcKind::Both => "C+G",
        }
    }
}

/// One process on one GPU.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GpuProc {
    /// Process id. In a container it may be a host PID.
    pub pid: u32,
    /// Its command name; `None` when `/proc/<pid>/comm` cannot be read.
    pub name: Option<String>,
    /// Compute, graphics or both.
    pub kind: ProcKind,
    /// The GPU's index.
    pub gpu: u16,
    /// GPU memory it uses, bytes; `None` when NVML cannot tell.
    pub mem: Option<u64>,
}

/// Every process on the GPUs shown, as a fact: largest memory first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GpuProcs(pub Vec<GpuProc>);

/// Merges one GPU's compute and graphics lists (`(pid, memory)` pairs) by
/// PID, keeping the larger memory figure, and names each with `name`.
pub fn merge(
    gpu: u16,
    compute: impl IntoIterator<Item = (u32, Option<u64>)>,
    graphics: impl IntoIterator<Item = (u32, Option<u64>)>,
    name: impl Fn(u32) -> Option<String>,
) -> Vec<GpuProc> {
    let mut merged: Vec<GpuProc> = Vec::new();
    let lists = compute
        .into_iter()
        .map(|p| (p, ProcKind::Compute))
        .chain(graphics.into_iter().map(|p| (p, ProcKind::Graphics)));
    for ((pid, mem), kind) in lists {
        if let Some(seen) = merged.iter_mut().find(|p| p.pid == pid) {
            if seen.kind != kind {
                seen.kind = ProcKind::Both;
            }
            seen.mem = seen.mem.max(mem);
        } else {
            merged.push(GpuProc {
                pid,
                name: None,
                kind,
                gpu,
                mem,
            });
        }
    }
    for proc in &mut merged {
        proc.name = name(proc.pid);
    }
    merged
}

/// Largest memory first (unknown last), then by PID and GPU.
pub fn sort(procs: &mut [GpuProc]) {
    procs.sort_by(|a, b| {
        b.mem
            .cmp(&a.mem)
            .then(a.pid.cmp(&b.pid))
            .then(a.gpu.cmp(&b.gpu))
    });
}

/// The command name in `/proc/<pid>/comm`, if readable.
pub fn comm(pid: u32) -> Option<String> {
    let text = fs::read_to_string(format!("/proc/{pid}/comm")).ok()?;
    let name = text.trim_end_matches('\n');
    (!name.is_empty()).then(|| name.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merges_by_pid_keeping_the_larger_memory() {
        let compute = [(10, Some(100)), (20, None), (10, Some(300))];
        let graphics = [(20, Some(50)), (30, Some(5))];
        let names = |pid| (pid != 30).then(|| format!("p{pid}"));
        let mut procs = merge(1, compute, graphics, names);
        sort(&mut procs);
        let rows: Vec<_> = procs
            .iter()
            .map(|p| (p.pid, p.kind, p.mem, p.name.clone(), p.gpu))
            .collect();
        assert_eq!(
            rows,
            [
                (10, ProcKind::Compute, Some(300), Some("p10".to_owned()), 1),
                (20, ProcKind::Both, Some(50), Some("p20".to_owned()), 1),
                (30, ProcKind::Graphics, Some(5), None, 1),
            ]
        );
    }

    #[test]
    fn reads_our_own_name() {
        assert!(comm(std::process::id()).is_some_and(|n| !n.is_empty()));
        assert_eq!(comm(u32::MAX), None);
    }
}
