use std::io::Write;

use eyre::{OptionExt, Result, bail};
use serde_json::json;

use crate::{Url, config::FetcherConfig, fetcher::Fetcher, prefetch::is_git_hash};

pub struct BuiltinsFetchGit;

impl<'a> Fetcher<'a> for BuiltinsFetchGit {
    fn fetch_nix(&self, out: &mut impl Write, url: &'a Url, mut cfg: FetcherConfig) -> Result<()> {
        let indent = " ".repeat(cfg.indent);
        let rev = cfg
            .rev
            .as_ref()
            .ok_or_eyre("builtins.fetchGit does not support feching the latest revision")?;
        let rev_key = if is_git_hash(rev) { "rev" } else { "ref" };

        writeln!(out, "builtins.fetchGit {{")?;

        if let Some(url) = cfg.overwrites.remove("url") {
            writeln!(out, "{indent}  {url} = {url};")?;
        } else {
            writeln!(out, r#"{indent}  url = "{url}";"#)?;
        }

        if let Some(rev_key) = &cfg.overwrite_rev {
            writeln!(out, "{indent}  {rev_key} = {rev};")?;
        } else if let Some(rev) = cfg.overwrites.remove(rev_key) {
            writeln!(out, "{indent}  {rev_key} = {rev};")?;
        } else {
            writeln!(out, r#"{indent}  {rev_key} = "{rev}";"#)?;
        }

        if let Some(submodules) = cfg.overwrites.remove("submodules") {
            writeln!(out, "{indent}  submodules = {submodules};")?;
        } else if matches!(cfg.submodules, Some(true)) {
            writeln!(out, "{indent}  submodules = true;")?;
        }

        cfg.write_nix_args(out, &indent)?;
        write!(out, "{indent}}}")?;

        Ok(())
    }

    fn fetch_hash(&self, _: &mut impl Write, _: &'a Url, _: FetcherConfig) -> Result<()> {
        bail!("builtins.fetchGit does not support hashes");
    }

    fn fetch_json(&self, out: &mut impl Write, url: &'a Url, cfg: FetcherConfig) -> Result<()> {
        let rev = cfg
            .rev
            .as_ref()
            .ok_or_eyre("builtins.fetchGit does not support feching the latest revision")?;
        let rev_key = if is_git_hash(rev) { "rev" } else { "ref" };

        let mut fetcher_args = json!({
            "url": url.as_str(),
            rev_key: rev,
        });

        if matches!(cfg.submodules, Some(true)) {
            fetcher_args["submodules"] = json!(true);
        }

        cfg.extend_fetcher_args(&mut fetcher_args, rev_key);

        serde_json::to_writer(
            out,
            &json!({
                "fetcher": "builtins.fetchGit",
                "args": fetcher_args,
            }),
        )?;

        Ok(())
    }

    fn to_json(&'a self, out: &mut impl Write, url: &'a Url, rev: Option<String>) -> Result<()> {
        let rev =
            rev.ok_or_eyre("builtins.fetchGit does not support feching the latest revision")?;
        let rev_key = if is_git_hash(&rev) { "rev" } else { "ref" };

        serde_json::to_writer(
            out,
            &json!({
                "fetcher": "builtins.fetchGit",
                "args": {
                    "url": url.as_str(),
                    rev_key: rev,
                },
            }),
        )?;

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use rustc_hash::FxHashMap;
    use serde_json::{Value, json};

    use super::BuiltinsFetchGit;
    use crate::{Url, config::FetcherConfig, fetcher::Fetcher};

    fn config_with_rev(rev: &str) -> FetcherConfig {
        FetcherConfig {
            rev: Some(rev.into()),
            submodules: None,
            nixpkgs: "<nixpkgs>".into(),
            indent: 0,
            args: FxHashMap::default(),
            args_str: FxHashMap::default(),
            overwrites: FxHashMap::default(),
            overwrites_str: FxHashMap::default(),
            overwrite_rev: None,
            overwrite_rev_str: None,
        }
    }

    #[test]
    fn rev_and_ref_in_all_outputs() {
        let url = Url {
            url: "https://github.com/xokdvium/test-sha256",
            path: "xokdvium/test-sha256",
        };
        let cases = [
            ("c6d9216d6580344353642e641d67217284434848", "rev"),
            (
                "997a72ecb387ff8b455a5fb60b100c752eebc48c5c78d50fb797765d8e9e43d6",
                "rev",
            ),
            ("refs/tags/v0.3.0", "ref"),
            ("refs/heads/dependabot/cargo/cargo-1cada0", "ref"),
            (
                "refs/heads/dependabot/cargo/cargo-1cada0-0123456789abcdef0123456",
                "ref",
            ),
        ];

        for (rev, expected_key) in cases {
            let mut nix_out = Vec::new();
            BuiltinsFetchGit
                .fetch_nix(&mut nix_out, &url, config_with_rev(rev))
                .unwrap();
            assert_eq!(
                String::from_utf8(nix_out).unwrap(),
                format!(
                    "builtins.fetchGit {{\n  url = \"https://github.com/xokdvium/test-sha256\";\n  {expected_key} = \"{rev}\";\n}}"
                ),
            );

            let expected_json = json!({
                "fetcher": "builtins.fetchGit",
                "args": {
                    "url": "https://github.com/xokdvium/test-sha256",
                    expected_key: rev,
                },
            });

            let mut json_out = Vec::new();
            BuiltinsFetchGit
                .fetch_json(&mut json_out, &url, config_with_rev(rev))
                .unwrap();
            assert_eq!(
                serde_json::from_slice::<Value>(&json_out).unwrap(),
                expected_json,
            );

            let mut parse_out = Vec::new();
            BuiltinsFetchGit
                .to_json(&mut parse_out, &url, Some(rev.into()))
                .unwrap();
            assert_eq!(
                serde_json::from_slice::<Value>(&parse_out).unwrap(),
                expected_json,
            );
        }
    }
}
