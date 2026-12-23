use std::{
    io::BufRead,
    process::{Command, Output, Stdio},
};

use eyre::{Result, bail, eyre};
use serde::Deserialize;

#[derive(Deserialize)]
struct PrefetchOutput {
    hash: String,
}

trait GetStdout {
    fn get_stdout(&mut self) -> Result<Vec<u8>>;
}

impl GetStdout for Command {
    fn get_stdout(&mut self) -> Result<Vec<u8>> {
        let Output { stdout, status, .. } = self.stderr(Stdio::inherit()).output()?;
        if !status.success() {
            bail!("command exited with {}", status);
        }
        Ok(stdout)
    }
}

macro_rules! info {
    ($($tt:tt)+) => {{
        use owo_colors::{OwoColorize, Stream, Style};
        eprintln!(
            "{}",
            format_args!($($tt)+).if_supports_color(Stream::Stderr, |text| text
                .style(Style::new().blue().bold()))
        );
    }};
}

pub fn flake_prefetch(flake_ref: String) -> Result<String> {
    info!(
        "$ nix flake prefetch --extra-experimental-features 'nix-command flakes' --json {flake_ref}"
    );
    Ok(serde_json::from_slice::<PrefetchOutput>(
        &Command::new("nix")
            .arg("flake")
            .arg("prefetch")
            .arg("--extra-experimental-features")
            .arg("nix-command flakes")
            .arg("--json")
            .arg(flake_ref)
            .get_stdout()?,
    )?
    .hash)
}

/// Whether `rev` is a full Git commit hash (40-char SHA-1 or 64-char SHA-256).
pub fn is_git_hash(rev: &str) -> bool {
    matches!(rev.len(), 40 | 64) && rev.bytes().all(|b| b.is_ascii_hexdigit())
}

fn git_prefetch_refs(
    git_scheme: bool,
    url: &str,
    rev_key: &str,
    rev: &str,
    submodules: bool,
) -> (Option<String>, String) {
    let prefix = if git_scheme { "" } else { "git+" };
    let submodules = if submodules { "&submodules=1" } else { "" };

    if rev_key == "rev" && is_git_hash(rev) {
        (
            None,
            format!("{prefix}{url}?allRefs=1&rev={rev}{submodules}"),
        )
    } else {
        let tag_ref = (!rev.starts_with("refs/"))
            .then(|| format!("{prefix}{url}?ref=refs/tags/{rev}{submodules}"));
        (tag_ref, format!("{prefix}{url}?ref={rev}{submodules}"))
    }
}

// work around for https://github.com/NixOS/nix/issues/5291
pub fn git_prefetch(
    git_scheme: bool,
    url: &str,
    rev_key: &str,
    rev: &str,
    submodules: bool,
) -> Result<String> {
    let (tag_ref, fallback_ref) = git_prefetch_refs(git_scheme, url, rev_key, rev, submodules);
    if let Some(tag_ref) = tag_ref
        && let hash @ Ok(_) = flake_prefetch(tag_ref)
    {
        return hash;
    }
    flake_prefetch(fallback_ref)
}

pub fn url_prefetch(url: &str) -> Result<String> {
    info!("$ nix store prefetch-file --json {url}");

    Ok(serde_json::from_slice::<PrefetchOutput>(
        &Command::new("nix")
            .arg("store")
            .arg("prefetch-file")
            .arg("--extra-experimental-features")
            .arg("nix-command")
            .arg("--json")
            .arg(url)
            .get_stdout()?,
    )?
    .hash)
}

pub fn fod_prefetch(expr: String) -> Result<String> {
    info!(
        "$ nix build --extra-experimental-features 'nix-command flakes' --impure --no-link --expr '{expr}'"
    );

    let Output {
        stdout,
        stderr,
        status,
    } = Command::new("nix")
        .arg("build")
        .arg("--extra-experimental-features")
        .arg("nix-command flakes")
        .arg("--impure")
        .arg("--no-link")
        .arg("--expr")
        .arg(expr)
        .output()?;

    if status.success() {
        bail!(
            "command succeeded unexpectedly\nstdout:\n{}",
            String::from_utf8_lossy(&stdout),
        );
    }

    let mut lines = stderr.lines();
    while let Some(line) = lines.next() {
        if !matches!(line, Ok(line) if line.trim_start().starts_with("specified:")) {
            continue;
        }
        let Some(line) = lines.next() else {
            break;
        };
        if let Ok(line) = line {
            let Some(hash) = line.trim_start().strip_prefix("got:") else {
                continue;
            };
            return Ok(hash.trim().into());
        }
    }

    Err(eyre!(
        "failed to find the hash from error messages\nstdout: {}\nstderr:\n{}",
        String::from_utf8_lossy(&stdout),
        String::from_utf8_lossy(&stderr),
    ))
}

#[cfg(test)]
mod tests {
    use super::{git_prefetch_refs, is_git_hash};
    use crate::{GitScheme, fetcher::Fetchgit, simple::SimpleFetcher};

    #[test]
    fn valid_hashes() {
        assert!(is_git_hash("c6d9216d6580344353642e641d67217284434848"));
        assert!(is_git_hash("C6D9216D6580344353642E641D67217284434848"));
        assert!(is_git_hash(
            "997a72ecb387ff8b455a5fb60b100c752eebc48c5c78d50fb797765d8e9e43d6"
        ));
        assert!(is_git_hash(
            "997A72ECB387FF8B455A5FB60B100C752EEBC48C5C78D50FB797765D8E9E43D6"
        ));
    }

    #[test]
    fn invalid_lengths() {
        for len in [0, 7, 39, 41, 50, 63, 65] {
            assert!(!is_git_hash(&"a".repeat(len)), "len {len}");
        }
    }

    #[test]
    fn non_hex_refs() {
        let ref_40 = "refs/heads/dependabot/cargo/cargo-1cada0";
        assert_eq!(ref_40.len(), 40);
        assert!(!is_git_hash(ref_40));

        let ref_64 = "refs/heads/dependabot/cargo/cargo-1cada0-0123456789abcdef0123456";
        assert_eq!(ref_64.len(), 64);
        assert!(!is_git_hash(ref_64));

        assert!(!is_git_hash(&format!("{}g", "a".repeat(39))));
        assert!(!is_git_hash(&format!("{}z", "a".repeat(63))));
    }

    #[test]
    fn prefetch_refs_for_hashes_and_hex_tags() {
        let fetcher = Fetchgit(GitScheme::No);
        let url = "https://github.com/xokdvium/test-sha256";
        let sha1 = "c6d9216d6580344353642e641d67217284434848";
        let sha256 = "997a72ecb387ff8b455a5fb60b100c752eebc48c5c78d50fb797765d8e9e43d6";

        for hash in [sha1, sha256] {
            let (rev_key, rev) = fetcher.rev_entry(hash);
            assert_eq!(
                git_prefetch_refs(false, url, rev_key, rev, true),
                (None, format!("git+{url}?allRefs=1&rev={hash}&submodules=1")),
            );

            let explicit_tag = format!("refs/tags/{hash}");
            let (tag_key, tag) = fetcher.rev_entry(&explicit_tag);
            assert_eq!(tag_key, "tag");
            assert_eq!(tag, hash);
            assert_eq!(
                git_prefetch_refs(false, url, tag_key, tag, false),
                (
                    Some(format!("git+{url}?ref=refs/tags/{hash}")),
                    format!("git+{url}?ref={hash}"),
                ),
            );
        }

        let (rev_key, rev) = fetcher.rev_entry("v0.3.0");
        assert_eq!(
            git_prefetch_refs(true, "git+https://example.com/repo", rev_key, rev, true),
            (
                Some("git+https://example.com/repo?ref=refs/tags/v0.3.0&submodules=1".into()),
                "git+https://example.com/repo?ref=v0.3.0&submodules=1".into(),
            ),
        );

        let (rev_key, rev) = fetcher.rev_entry("refs/heads/main");
        assert_eq!(
            git_prefetch_refs(false, url, rev_key, rev, false),
            (None, format!("git+{url}?ref=refs/heads/main")),
        );
    }
}
