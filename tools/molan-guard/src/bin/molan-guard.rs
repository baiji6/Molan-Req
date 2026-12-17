//! 加固打包 CLI。
//!
//! ```text
//! molan-guard pack   --in libmolan_core.so --out molan_core.pak [--seed xxx]
//! molan-guard unpack --in molan_core.pak    --out libmolan_core.so
//! molan-guard verify --in molan_core.pak
//! molan-guard env
//! ```

use std::process::ExitCode;

use molan_guard::{check_env, pack, unpack, Flags};

fn usage() -> ExitCode {
    eprintln!(
        "用法：
  molan-guard pack   --in <so>  --out <pak> [--seed <种子>]
  molan-guard unpack --in <pak> --out <so>
  molan-guard verify --in <pak>
  molan-guard env"
    );
    ExitCode::from(2)
}

fn arg(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .cloned()
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first().map(String::as_str) else {
        return usage();
    };

    match cmd {
        "pack" => {
            let (Some(input), Some(output)) = (arg(&args, "--in"), arg(&args, "--out")) else {
                return usage();
            };
            if let Some(seed) = arg(&args, "--seed") {
                std::env::set_var("MOLAN_GUARD_SEED", seed);
            }
            let plain = match std::fs::read(&input) {
                Ok(b) => b,
                Err(e) => {
                    eprintln!("读不了 {input}：{e}");
                    return ExitCode::FAILURE;
                }
            };
            let pak = pack(&plain, Flags(Flags::ELF));
            if let Err(e) = std::fs::write(&output, &pak) {
                eprintln!("写不了 {output}：{e}");
                return ExitCode::FAILURE;
            }
            println!(
                "packed {input} ({} B) -> {output} ({} B, +{} B 头)",
                plain.len(),
                pak.len(),
                pak.len() - plain.len()
            );
            ExitCode::SUCCESS
        }
        "unpack" => {
            let (Some(input), Some(output)) = (arg(&args, "--in"), arg(&args, "--out")) else {
                return usage();
            };
            let pak = match std::fs::read(&input) {
                Ok(b) => b,
                Err(e) => {
                    eprintln!("读不了 {input}：{e}");
                    return ExitCode::FAILURE;
                }
            };
            match unpack(&pak) {
                Ok((plain, _)) => match std::fs::write(&output, &plain) {
                    Ok(_) => {
                        println!("unpacked {input} -> {output} ({} B)", plain.len());
                        ExitCode::SUCCESS
                    }
                    Err(e) => {
                        eprintln!("写不了 {output}：{e}");
                        ExitCode::FAILURE
                    }
                },
                Err(e) => {
                    eprintln!("解包失败：{e}");
                    ExitCode::FAILURE
                }
            }
        }
        "verify" => {
            let Some(input) = arg(&args, "--in") else {
                return usage();
            };
            let pak = match std::fs::read(&input) {
                Ok(b) => b,
                Err(e) => {
                    eprintln!("读不了 {input}：{e}");
                    return ExitCode::FAILURE;
                }
            };
            match unpack(&pak) {
                Ok((plain, flags)) => {
                    println!(
                        "OK {input}: {} B 明文，flags={:#06x}，ELF={}",
                        plain.len(),
                        flags.0,
                        flags.has(Flags::ELF)
                    );
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("校验失败：{e}");
                    ExitCode::FAILURE
                }
            }
        }
        "env" => {
            let flags = check_env();
            if flags == 0 {
                println!("环境干净（没有调试器、没有可疑变量）");
            } else {
                println!("可疑原因位：{flags:#b}");
                for (bit, name) in [
                    (molan_guard::envcheck::TRACED, "被 ptrace 跟踪"),
                    (molan_guard::envcheck::TRACER_PID, "TracerPid 非 0"),
                    (molan_guard::envcheck::DEBUG_ENV, "调试相关环境变量"),
                    (molan_guard::envcheck::EMULATOR, "模拟器"),
                ] {
                    if flags & bit != 0 {
                        println!("  - {name}");
                    }
                }
            }
            ExitCode::SUCCESS
        }
        _ => usage(),
    }
}
