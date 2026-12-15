#![forbid(unsafe_code)]
//! SigmaOS-installation-logging — installer log discovery & triage.
//!
//! Locates logs from common installers (casper/ubiquity, calamares,
//! anaconda, autoyast, subiquity), classifies severity, and
//! extracts failure lines.

/// Known installer log locations.
pub const INSTALLER_DIRS: &[(&str, &str)] = &[
    ("/var/log/installer", "casper/ubiquity (live session)"),
    ("/var/log/calamares", "calamares"),
    ("/var/log/anaconda", "anaconda (RHEL-family)"),
    ("/var/log/autoyast", "autoyast (SUSE)"),
    ("/var/log/subiquity", "subiquity (Ubuntu server)"),
    ("/var/log/installer/syslog", "casper syslog"),
    ("/var/log/syslog", "system syslog"),
];

/// Severity classification for a log line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Info,
    Notice,
    Warning,
    Error,
    Critical,
}

pub fn classify(line: &str) -> Severity {
    let l = line.to_lowercase();
    if l.contains("critical")
        || l.contains("panic")
        || l.contains("segfault")
        || l.contains("traceback")
    {
        Severity::Critical
    } else if l.contains("error")
        || l.contains("failed")
        || l.contains("failure")
        || l.contains("denied")
    {
        Severity::Error
    } else if l.contains("warn") || l.contains("warning") {
        Severity::Warning
    } else if l.contains("notice") {
        Severity::Notice
    } else {
        Severity::Info // includes "info"-prefixed lines
    }
}

/// A log file found.
#[derive(Debug, Clone)]
pub struct LogFile {
    pub path: String,
    pub installer: String,
    pub size: u64,
    pub compressed: bool,
}

/// Discover installer logs present on the system.
pub fn discover() -> Vec<LogFile> {
    discover_dirs(INSTALLER_DIRS)
}

fn discover_dirs(dirs: &[(&str, &str)]) -> Vec<LogFile> {
    let mut out = Vec::new();
    for (path, inst) in dirs {
        let p = std::path::Path::new(path);
        if p.is_dir() {
            if let Ok(rd) = std::fs::read_dir(p) {
                for e in rd.flatten() {
                    if let Ok(md) = e.metadata() {
                        if md.is_file() {
                            let name = e.file_name().to_string_lossy().to_string();
                            out.push(LogFile {
                                path: e.path().to_string_lossy().to_string(),
                                installer: inst.to_string(),
                                size: md.len(),
                                compressed: name.ends_with(".gz")
                                    || name.ends_with(".bz2")
                                    || name.ends_with(".xz"),
                            });
                        }
                    }
                }
            }
        } else if p.is_file() {
            out.push(LogFile {
                path: path.to_string(),
                installer: inst.to_string(),
                size: std::fs::metadata(p).map(|m| m.len()).unwrap_or(0),
                compressed: path.ends_with(".gz"),
            });
        }
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out
}

/// Read a log file (transparent gzip via zcat for .gz).
pub fn read_log(path: &str) -> Result<String, String> {
    if path.ends_with(".gz") {
        let out = std::process::Command::new("zcat")
            .arg(path)
            .output()
            .map_err(|e| format!("zcat: {e}"))?;
        return Ok(String::from_utf8_lossy(&out.stdout).to_string());
    }
    std::fs::read_to_string(path).map_err(|e| format!("read {path}: {e}"))
}

/// Scan a log for problems.
#[derive(Debug, Default)]
pub struct ScanResult {
    pub lines: usize,
    pub by_severity: [usize; 5], // Info Notice Warning Error Critical
    pub error_lines: Vec<(usize, String)>,
    pub critical_lines: Vec<(usize, String)>,
}

pub fn scan(text: &str) -> ScanResult {
    let mut r = ScanResult::default();
    for (i, line) in text.lines().enumerate() {
        r.lines += 1;
        let sev = classify(line);
        r.by_severity[sev as usize] += 1;
        if sev >= Severity::Error {
            let entry = (i + 1, line.trim().chars().take(200).collect());
            if sev >= Severity::Critical {
                r.critical_lines.push(entry);
            } else {
                r.error_lines.push(entry);
            }
        }
    }
    r
}

/// Ubiquity/casper version file content.
pub fn installer_version() -> Option<String> {
    std::fs::read_to_string("/var/log/installer/version")
        .ok()
        .map(|s| s.trim().to_string())
}

/// Partman log: count partition operations.
pub fn partman_summary(text: &str) -> (usize, usize) {
    let mut parts = 0;
    let mut ops = 0;
    for l in text.lines() {
        if l.contains("partition") || l.contains("Partition") {
            parts += 1;
        }
        if l.contains("mkfs") || l.contains("mkswap") || l.contains("mount") {
            ops += 1;
        }
    }
    (parts, ops)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn severity_classes() {
        assert_eq!(classify("info: started"), Severity::Info);
        assert_eq!(classify("WARNING: something"), Severity::Warning);
        assert_eq!(classify("Error: failed to mount"), Severity::Error);
        assert_eq!(classify("critical: panic"), Severity::Critical);
        assert_eq!(
            classify("Traceback (most recent call last)"),
            Severity::Critical
        );
    }

    #[test]
    fn scan_counts() {
        let t = "info ok\nwarning hmm\nerror bad\ncritical worse\n";
        let r = scan(t);
        assert_eq!(r.lines, 4);
        assert_eq!(r.error_lines.len(), 1);
        assert_eq!(r.critical_lines.len(), 1);
    }

    #[test]
    fn discover_finds_installer_dir() {
        // Arrange — a fake installer log tree in a temp dir
        let tmp = std::env::temp_dir().join(format!(
            "sigmaos-instlog-{}",
            std::process::id()
        ));
        let inst_dir = tmp.join("installer");
        std::fs::create_dir_all(&inst_dir).unwrap();
        std::fs::write(inst_dir.join("syslog"), "info ok\n").unwrap();
        let dirs: &[(&str, &str)] = &[(
            inst_dir.to_str().unwrap(),
            "casper/ubiquity (live session)",
        )];

        // Act
        let v = discover_dirs(dirs);

        // Assert
        assert_eq!(v.len(), 1);
        assert!(v[0].installer.contains("casper"));
        assert!(v[0].path.ends_with("syslog"));
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
