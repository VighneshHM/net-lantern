//! The `netlantern-lab` binary: run every lab script with jitter and print the report.

use std::path::PathBuf;
use std::process::ExitCode;

use netlantern_lab::bench::{bench, BenchOptions};
use netlantern_lab::LabError;

fn parse_args(args: &[String]) -> Result<BenchOptions, LabError> {
    let mut o = BenchOptions {
        dir: PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenarios/lab")),
        runs: 20,
        seed: 1,
        filter: None,
        workers: std::thread::available_parallelism().map_or(1, usize::from),
    };
    let mut it = args.iter();
    while let Some(flag) = it.next() {
        let mut value = || {
            it.next()
                .cloned()
                .ok_or_else(|| LabError::Usage(format!("{flag} needs a value")))
        };
        match flag.as_str() {
            "--runs" => {
                let v = value()?;
                o.runs = v
                    .parse()
                    .map_err(|_| LabError::Usage(format!("--runs needs a number, got \"{v}\"")))?;
            }
            "--seed" => {
                let v = value()?;
                o.seed = v
                    .parse()
                    .map_err(|_| LabError::Usage(format!("--seed needs a number, got \"{v}\"")))?;
            }
            "--script" => o.filter = Some(value()?),
            "--dir" => o.dir = PathBuf::from(value()?),
            other => {
                return Err(LabError::Usage(format!(
                    "unknown argument \"{other}\"; usage: netlantern-lab [--runs N] [--seed S] [--script NAME] [--dir PATH]"
                )))
            }
        }
    }
    Ok(o)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match parse_args(&args).and_then(|o| bench(&o)) {
        Ok(report) => {
            print!("{}", report.render());
            if report.accuracy() == Some(1.0) {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            }
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn no_arguments_give_the_defaults() {
        let o = parse_args(&[]).unwrap();
        assert_eq!((o.runs, o.seed, o.filter.is_none()), (20, 1, true));
        assert!(o.dir.ends_with("scenarios/lab"));
        assert!(o.workers >= 1);
    }

    #[test]
    fn each_option_sets_its_value() {
        let o = parse_args(&args(&["--runs", "5", "--seed", "9", "--script", "router"])).unwrap();
        assert_eq!(
            (o.runs, o.seed, o.filter.as_deref()),
            (5, 9, Some("router"))
        );
    }

    #[test]
    fn bad_arguments_are_usage_errors() {
        assert!(matches!(
            parse_args(&args(&["--runs", "x"])),
            Err(LabError::Usage(_))
        ));
        assert!(matches!(
            parse_args(&args(&["--bogus"])),
            Err(LabError::Usage(_))
        ));
    }
}
