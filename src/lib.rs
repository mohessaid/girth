//! Girth: just-in-time, project-scoped agent skills.

pub mod advise;
pub mod config;
pub mod drift;
pub mod fetch;
pub mod frontmatter;
pub mod harness;
pub mod import;
pub mod keeper;
pub mod ledger;
pub mod lens;
pub mod link;
pub mod mcp_lens;
pub mod measure;
pub mod meter;
pub mod outcome;
pub mod plan;
pub mod price;
pub mod record;
pub mod risk;
pub mod schema;
pub mod search;
pub mod sections;
pub mod share;
pub mod show;
pub mod skill;
pub mod stats;
pub mod taste;
#[cfg(test)]
pub(crate) mod testutil;
pub mod trial;
pub mod validate;
pub mod versions;
pub mod xray;
