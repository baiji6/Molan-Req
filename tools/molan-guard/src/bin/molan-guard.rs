//! 加固打包 CLI。
//!
//! ```text
//! molan-guard pack   --in libmolan_core.so --out molan_core.pak [--seed xxx]
//! molan-guard unpack --in molan_core.pak    --out libmolan_core.so
//! molan-guard verify --in molan_core.pak
//! molan-guard env
//!
//! molan-guard apk protect --in app.apk --out app-protected.apk
//! molan-guard apk sig --in app.apk
//! ```

use std::process::ExitCode;

use molan_guard::apk::{self, WriteOpts};
use molan_guard::{check_env, pack, unpack, Flags};

fn usage() -> ExitCode {
    eprintln!(
        "用法：
  molan-guard pack   --in <so>  --out <pak> [--seed <种子>]
  molan-guard unpack --in <pak> --out <so>
  molan-guard verify --in <pak>
  molan-guard env

  molan-guard apk protect --in <apk> --out <apk> [--pseudo] [--date YYYY-MM-DD]
  molan-guard apk align    --in <apk> --out <apk>
  molan-guard apk strip    --in <apk> --out <apk> [--drop <通配符>]...
  molan-guard apk pseudo   --in <apk> --out <apk> [--undo]
  molan-guard apk touch    --in <apk> --out <apk> [--date YYYY-MM-DD]
  molan-guard apk sig      --in <apk>"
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
        "apk" => {
            let Some(sub) = args.get(1).map(String::as_str) else {
                return usage();
            };
            let input = arg(&args, "--in");
            if let Some(input) = &input {
                if sub == "sig" {
                    return print_sig(input);
                }
            }
            let (Some(input), Some(output)) = (input, arg(&args, "--out")) else {
                return usage();
            };
            let mut opts = WriteOpts {
                align: true,
                drop_v1: true,
                ..Default::default()
            };
            match sub {
                "align" => {
                    opts.strip.clear();
                }
                "strip" => {
                    opts.strip = collect(&args, "--drop");
                    if opts.strip.is_empty() {
                        opts.strip = default_strip();
                    }
                }
                "pseudo" => {
                    opts.strip.clear();
                    opts.align = false;
                    opts.pseudo = Some(!args.iter().any(|a| a == "--undo"));
                }
                "touch" => {
                    opts.strip.clear();
                    opts.align = false;
                    opts.touch = Some(parse_date(arg(&args, "--date").as_deref()));
                }
                "protect" => {
                    opts.strip = default_strip();
                    opts.touch = arg(&args, "--date")
                        .as_deref()
                        .map(|d| parse_date(Some(d)))
                        .or_else(|| Some(apk::dos_stamp(2026, 1, 1)));
                    if args.iter().any(|a| a == "--pseudo") {
                        opts.pseudo = Some(true);
                    }
                }
                _ => return usage(),
            }
            match apk::transform(&input, &output, &opts) {
                Ok(st) => {
                    println!(
                        "{sub}: {} 项 -> {} 项，{} B -> {} B（{}）",
                        st.entries_before,
                        st.entries_after,
                        st.bytes_before,
                        st.bytes_after,
                        if st.bytes_after >= st.bytes_before { "+" } else { "-" }
                    );
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("{sub} 失败：{e}");
                    ExitCode::FAILURE
                }
            }
        }
        _ => usage(),
    }
}

fn collect(args: &[String], flag: &str) -> Vec<String> {
    args.iter()
        .enumerate()
        .filter(|(_, a)| a.as_str() == flag)
        .filter_map(|(i, _)| args.get(i + 1).cloned())
        .collect()
}

/// 精简时默认丢的东西：只丢确定没用的，别动 Flutter 真正要读的资源。
fn default_strip() -> Vec<String> {
    vec![
        "DebugProbesKt.bin".into(),
        "kotlin-tooling-metadata.json".into(),
        "META-INF/*.version".into(),
        "*.debug".into(),
        "**/*.dSYM".into(),
        "assets/flutter_assets/NOTICES.Z".into(),
    ]
}

fn parse_date(s: Option<&str>) -> (u16, u16) {
    let s = s.unwrap_or("2026-01-01");
    let mut it = s.split('-');
    let y: u16 = it.next().and_then(|x| x.parse().ok()).unwrap_or(2026);
    let m: u16 = it.next().and_then(|x| x.parse().ok()).unwrap_or(1);
    let d: u16 = it.next().and_then(|x| x.parse().ok()).unwrap_or(1);
    apk::dos_stamp(y.max(1980).min(2107), m.clamp(1, 12), d.clamp(1, 28))
}

/// 查看签名：先报用到哪些方案，再报证书指纹。
fn print_sig(input: &str) -> ExitCode {
    let bytes = match std::fs::read(input) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("读不了 {input}：{e}");
            return ExitCode::FAILURE;
        }
    };
    let pseudo = apk::detect_pseudo(&bytes).unwrap_or(false);
    match apk::inspect_sig(&bytes) {
        Ok(info) => {
            println!("v1(JAR): {}", if info.v1 { "有" } else { "无" });
            println!("v2    : {}", if info.v2 { "有" } else { "无" });
            println!("v3    : {}", if info.v3 { "有" } else { "无" });
            println!("伪加密: {}", if pseudo { "是（部分工具会当成加密包）" } else { "否" });
            for (i, c) in info.certs.iter().enumerate() {
                println!("证书 #{i}: SHA-256 {}", apk::cert_sha256(c));
            }
            if info.certs.is_empty() {
                println!("没有读到证书（未签名，或者只有 v1）");
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("解析签名失败：{e}");
            ExitCode::FAILURE
        }
    }
}
