//! H5 (#88): my teams come from `gh api user/teams`, page by page, parse
//! into typed `MyTeam`s and replace the `my_team` cache only when every
//! page parsed.

use super::{
    check::*,
    client::{FixtureGhClient, GhClient, TEAMS_PAGE_SIZE as N},
    error::GhError,
};
use serde_json::{Value, json};
use std::sync::Mutex;

fn load(name: &str) -> String {
    std::fs::read_to_string(format!("tests/fixtures/{name}")).expect("fixture")
}

#[derive(Default)]
struct MemCache {
    teams: Option<Vec<MyTeam>>,
    writes: usize,
}
impl GhCache for MemCache {
    fn replace_my_teams(&mut self, t: &[MyTeam]) {
        self.teams = Some(t.to_vec());
        self.writes += 1;
    }
    fn log_rate_limits(&mut self, _: &[RateSample]) {}
}

/// Serves `pages[p - 1]` for page p (a missing page is a Parse error, as
/// in `FixtureGhClient`) and logs every page asked for.
struct Pages {
    pages: Vec<String>,
    asked: Mutex<Vec<u32>>,
}
impl Pages {
    fn new(pages: Vec<String>) -> Self {
        Pages {
            pages,
            asked: Mutex::new(Vec::new()),
        }
    }
    fn asked(&self) -> Vec<u32> {
        self.asked.lock().unwrap().clone()
    }
}
impl GhClient for Pages {
    async fn auth_status(&self) -> Result<String, GhError> {
        unreachable!("teams only")
    }
    async fn viewer(&self) -> Result<Value, GhError> {
        unreachable!("teams only")
    }
    async fn graphql(&self, _: &str, _: &[(&str, &str)]) -> Result<Value, GhError> {
        unreachable!("teams only")
    }
    async fn rate_limit(&self) -> Result<Value, GhError> {
        unreachable!("teams only")
    }
    async fn my_teams(&self, page: u32) -> Result<Value, GhError> {
        self.asked.lock().unwrap().push(page);
        let body = self
            .pages
            .get(page as usize - 1)
            .ok_or_else(|| GhError::Parse(format!("no page {page}")))?;
        serde_json::from_str(body).map_err(|e| GhError::Parse(e.to_string()))
    }
}

/// A page of `n` teams numbered from `from`, alternating two orgs.
fn page(from: usize, n: usize) -> String {
    let items: Vec<Value> = (from..from + n)
        .map(|i| {
            json!({"slug": format!("team-{i}"),
                   "organization": {"login": if i % 2 == 0 { "example-org" } else { "example-labs" }}})
        })
        .collect();
    serde_json::to_string(&items).unwrap()
}

fn slugs(t: &[MyTeam]) -> Vec<String> {
    t.iter().map(|t| t.team_slug.clone()).collect()
}

// --- H5 clause 1 (#88): the user/teams fixture parses into typed teams and is cached ---

#[tokio::test]
async fn h5_c1_fixture_page_parses_into_typed_teams_and_is_cached() {
    let c = FixtureGhClient {
        files: [("my_teams".to_string(), load("my_teams.json"))].into(),
    };
    let mut k = MemCache::default();
    let got = refresh_my_teams(&c, &mut k).await.unwrap();
    let want: Vec<MyTeam> = ["core", "docs"]
        .into_iter()
        .map(|s| MyTeam {
            org_login: "example-org".into(),
            team_slug: s.into(),
        })
        .collect();
    assert_eq!(got, want);
    assert_eq!(k.teams, Some(want));
    assert_eq!(k.writes, 1);
}

// --- H5 clause 2 (#88): teams are fetched across paginated responses, stopping at the first short page ---

#[tokio::test]
async fn h5_c2_pages_are_joined_in_order_until_a_short_page() {
    for (sizes, want_pages) in [
        (vec![3], vec![1]),
        (vec![N, 7], vec![1, 2]),
        (vec![N, N, 1], vec![1, 2, 3]),
        // A full page is followed by a request for the next; an empty one ends it.
        (vec![N, 0], vec![1, 2]),
        (vec![0], vec![1]),
    ] {
        let mut from = 0;
        let pages: Vec<String> = sizes
            .iter()
            .map(|&n| {
                let p = page(from, n);
                from += n;
                p
            })
            .collect();
        let c = Pages::new(pages);
        let mut k = MemCache::default();
        let got = refresh_my_teams(&c, &mut k).await.unwrap();
        assert_eq!(c.asked(), want_pages, "{sizes:?}");
        let total: usize = sizes.iter().sum();
        assert_eq!(
            slugs(&got),
            (0..total).map(|i| format!("team-{i}")).collect::<Vec<_>>(),
            "{sizes:?}"
        );
        assert_eq!(
            got[..].first().map(|t| t.org_login.as_str()),
            (total > 0).then_some("example-org")
        );
        assert_eq!(k.teams.as_deref(), Some(&got[..]), "{sizes:?}");
        assert_eq!(k.writes, 1, "{sizes:?}");
    }
}

#[tokio::test]
async fn h5_c2_a_failed_or_bad_later_page_caches_nothing() {
    let old = vec![MyTeam {
        org_login: "old-org".into(),
        team_slug: "keep".into(),
    }];
    for second in [
        None,
        Some(r#"[{"slug": "x"}]"#.to_string()),
        Some(r#"{"message": "Not Found"}"#.to_string()),
        Some("[{\"slug\": \"a\", \"organization\": {\"login\": \"o\"}".to_string()),
        Some(r#"[{"slug": " ", "organization": {"login": "o"}}]"#.to_string()),
    ] {
        let mut pages = vec![page(0, N)];
        pages.extend(second.clone());
        let c = Pages::new(pages);
        let mut k = MemCache {
            teams: Some(old.clone()),
            writes: 0,
        };
        let got = refresh_my_teams(&c, &mut k).await;
        assert!(matches!(got, Err(GhError::Parse(_))), "{second:?}: {got:?}");
        assert_eq!(c.asked(), vec![1, 2], "{second:?}");
        assert_eq!(k.teams.as_deref(), Some(&old[..]), "{second:?}");
        assert_eq!(k.writes, 0, "{second:?}");
    }
}

#[tokio::test]
async fn h5_c2_pagination_is_capped() {
    let c = Pages::new(
        (0..MAX_TEAM_PAGES as usize + 1)
            .map(|i| page(i * N, N))
            .collect(),
    );
    let mut k = MemCache::default();
    let got = refresh_my_teams(&c, &mut k).await;
    assert!(matches!(got, Err(GhError::Parse(_))), "{got:?}");
    assert_eq!(c.asked(), (1..=MAX_TEAM_PAGES).collect::<Vec<_>>());
    assert_eq!(k.writes, 0);
}

#[tokio::test]
async fn h5_c2_gh_failures_on_any_page_pass_through_typed() {
    struct FailAt(u32, GhError);
    impl GhClient for FailAt {
        async fn auth_status(&self) -> Result<String, GhError> {
            unreachable!()
        }
        async fn viewer(&self) -> Result<Value, GhError> {
            unreachable!()
        }
        async fn graphql(&self, _: &str, _: &[(&str, &str)]) -> Result<Value, GhError> {
            unreachable!()
        }
        async fn rate_limit(&self) -> Result<Value, GhError> {
            unreachable!()
        }
        async fn my_teams(&self, p: u32) -> Result<Value, GhError> {
            if p == self.0 {
                Err(self.1.clone())
            } else {
                Ok(serde_json::from_str(&page(0, N)).unwrap())
            }
        }
    }
    for at in [1, 2] {
        for e in [
            GhError::RateLimited { reset: 9 },
            GhError::Network("down".into()),
            GhError::NotAuthenticated,
        ] {
            let mut k = MemCache::default();
            assert_eq!(
                refresh_my_teams(&FailAt(at, e.clone()), &mut k).await,
                Err(e.clone())
            );
            assert_eq!(k.writes, 0, "{at}: {e:?}");
        }
    }
}
