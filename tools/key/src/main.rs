// Copyright (C) 2026 the Smooth Glass project.
// SPDX-License-Identifier: AGPL-3.0-only

//! Makes the key that releases of Lens are signed with. Whoever makes the releases runs this once, and nobody else sees the secret half:
//! it goes to the secrets of the repository on GitHub and into one file for safekeeping, and is never shown.
//!
//! `lens-key [--try] [--replace]`. `--try`: a key to throw away, which goes nowhere but into the folder for temporary files.
use base64::Engine as _;
use std::io::{Cursor, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

const REPO: &str = "pmwork-personal/smooth-lens";
const NAME: &str = "MINISIGN_SECRET_KEY";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |a: &str| args.iter().any(|x| x == a);
    if let Some(other) = args.iter().find(|a| !["--try", "--replace"].contains(&a.as_str())) {
        println!("Not known: {other}. Nothing was done.");
        return ExitCode::FAILURE;
    }
    match make(has("--try"), has("--replace")) {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            println!("\nIt did not work: {why}");
            ExitCode::FAILURE
        }
    }
}

fn make(only_try: bool, replace: bool) -> Result<(), String> {
    if !only_try && has_one()? && !replace {
        return Err(format!("{REPO} has a key already. A new one would lock out every Lens that knows only the old one. Nothing was changed."));
    }
    let home = if only_try { std::env::temp_dir() } else { std::env::var_os("USERPROFILE").map(PathBuf::from).ok_or("the folder of this account is not known")? };
    let safe = home.join(if only_try { "Lens update key (try).txt" } else { "Lens update key (secret).txt" });

    let pair = minisign::KeyPair::generate_unencrypted_keypair().map_err(|e| e.to_string())?;
    let secret = pair.sk.to_box(None).map_err(|e| e.to_string())?.to_string();
    let public = pair.pk.to_base64();
    signs(&secret, &public)?;

    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(&safe).map_err(|e| format!("{}: {e}", safe.display()))?;
    file.write_all(secret.as_bytes()).and_then(|()| file.sync_all()).map_err(|e| format!("{}: {e}", safe.display()))?;
    drop(file);
    // The one that is kept is the one that works.
    let kept = std::fs::read_to_string(&safe).map_err(|e| e.to_string()).and_then(|t| signs(&t, &public));
    let sent = kept.and_then(|()| if only_try { Ok(()) } else { send(&secret) });
    if let Err(why) = sent {
        let _ = std::fs::remove_file(&safe);
        return Err(format!("{why} No key was kept."));
    }
    let shown = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)).unwrap_or_default().join(if only_try { "public-try.txt" } else { "public.txt" });
    std::fs::write(&shown, format!("{public}\n")).map_err(|e| format!("{}: {e}. The public half is {public}", shown.display()))?;

    println!("The key is made{}.\n", if only_try { ", only to try" } else { "" });
    println!("  Public half, for everybody:   {public}");
    if !only_try {
        println!("  Secret half:                  in the secrets of {REPO}");
    }
    println!("  Your copy of the secret half: {}\n", safe.display());
    println!("Put what is in that file into your password manager, then delete the file. Show it to nobody, not even to an assistant.");
    Ok(())
}

/// Read back as the release tool does it, the secret half signs what the public half accepts.
fn signs(secret: &str, public: &str) -> Result<(), String> {
    let bad = |e: String| format!("the new key does not check out ({e}).");
    let line = secret.lines().map(str::trim).rfind(|l| !l.is_empty() && !l.starts_with("untrusted comment:")).ok_or_else(|| bad("empty".into()))?;
    let bytes = base64::engine::general_purpose::STANDARD.decode(line).map_err(|e| bad(e.to_string()))?;
    let sk = minisign::SecretKey::from_bytes(&bytes).map_err(|e| bad(e.to_string()))?;
    let pk = minisign::PublicKey::from_base64(public).map_err(|e| bad(e.to_string()))?;
    let signature = minisign::sign(None, &sk, Cursor::new(b"Lens"), None, None).map_err(|e| bad(e.to_string()))?;
    minisign::verify(&pk, &signature, Cursor::new(b"Lens"), true, false, false).map_err(|e| bad(e.to_string()))
}

/// Does the repository have such a secret? GitHub tells the names of them, never what they are.
fn has_one() -> Result<bool, String> {
    let out = Command::new("gh").args(["secret", "list", "--repo", REPO]).output().map_err(|e| format!("GitHub's program gh could not be started ({e})."))?;
    if !out.status.success() {
        return Err(format!("GitHub did not answer: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).lines().any(|l| l.split_whitespace().next() == Some(NAME)))
}
/// By its input and not as an argument, which other programs could read.
fn send(secret: &str) -> Result<(), String> {
    let failed = |e: String| format!("GitHub did not take the secret half ({e}).");
    let mut gh = Command::new("gh").args(["secret", "set", NAME, "--repo", REPO]).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().map_err(|e| failed(e.to_string()))?;
    gh.stdin.take().ok_or_else(|| failed("no input".into()))?.write_all(secret.as_bytes()).map_err(|e| failed(e.to_string()))?;
    let out = gh.wait_with_output().map_err(|e| failed(e.to_string()))?;
    if !out.status.success() {
        return Err(failed(String::from_utf8_lossy(&out.stderr).trim().to_string()));
    }
    if !has_one()? {
        return Err(failed("it is not in the list".into()));
    }
    Ok(())
}
