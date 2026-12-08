#![forbid(unsafe_code)]
fn human(n: u64) -> String {
    if n >= 1 << 20 {
        format!("{:.1}M", n as f64 / (1 << 20) as f64)
    } else if n >= 1 << 10 {
        format!("{:.1}K", n as f64 / (1 << 10) as f64)
    } else {
        format!("{n}")
    }
}

fn main() {
    let logs = installation_logging::discover();
    if logs.is_empty() {
        println!("no installer logs found");
        return;
    }
    println!(
        "installer version: {:?}",
        installation_logging::installer_version()
    );
    println!("{} log files:", logs.len());
    for f in &logs {
        println!("  {:>8} {} ({})", human(f.size), f.path, f.installer);
    }
    println!("--- scan ---");
    for f in logs
        .iter()
        .filter(|f| !f.path.ends_with(".gz") || f.size < 5_000_000)
    {
        match installation_logging::read_log(&f.path) {
            Ok(t) => {
                let r = installation_logging::scan(&t);
                println!(
                    "{}: {} lines, E{} W{} C{}",
                    f.path, r.lines, r.by_severity[3], r.by_severity[2], r.by_severity[4]
                );
                for (ln, l) in r.error_lines.iter().take(3) {
                    println!("  L{ln}: {l}");
                }
                for (ln, l) in r.critical_lines.iter().take(2) {
                    println!("  L{ln} CRIT: {l}");
                }
            }
            Err(e) => println!("{}: {e}", f.path),
        }
    }
}
