use eyre::Result;

use crate::{
    fetcher::FetchFromGitea,
    impl_fetcher,
    simple::{RevKey, SimpleFetcher, SimpleGitFetcher},
};

pub struct FetchFromCodeberg;
impl_fetcher!(FetchFromCodeberg);

impl SimpleFetcher<'_, 2> for FetchFromCodeberg {
    const KEYS: [&'static str; 2] = FetchFromGitea::KEYS;
    const NAME: &'static str = "fetchFromCodeberg";
    const REV_KEY: RevKey = FetchFromGitea::REV_KEY;
    const SUBMODULES_KEY: Option<&'static str> = FetchFromGitea::SUBMODULES_KEY;

    fn fetch_rev(&self, values: &[&str; 2]) -> Result<String> {
        Self::GITEA.fetch_rev(values)
    }
}

impl FetchFromCodeberg {
    const GITEA: FetchFromGitea<'static> = FetchFromGitea("codeberg.org");
}

impl SimpleGitFetcher<'_, 2> for FetchFromCodeberg {
    fn get_flake_ref(&self, values: &[&str; 2], rev: &str) -> String {
        Self::GITEA.get_flake_ref(values, rev)
    }

    fn get_repo_url(&self, values: &[&str; 2]) -> String {
        Self::GITEA.get_repo_url(values)
    }
}
