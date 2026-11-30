//! Container parts (catalog page `package.md`): the main part's name, the authoring
//! version from `docProps/app.xml`, and the title from the core properties.

use craft_opc::{Oversized, Package};

use super::context::soft_part;
use crate::model::{AppVersion, Element};
use crate::{Limits, StoryError};

/// Open the package with the importer's limits.
pub(crate) fn open(bytes: &[u8], limits: Limits) -> Result<Package, StoryError> {
    let opc = craft_opc::Limits {
        max_entries: limits.max_entries,
        max_part: limits.max_part_bytes,
        max_total: limits.max_total_bytes,
        max_work: limits.max_total_bytes,
        oversized: Oversized::Skip,
    };
    Package::open(bytes, &opc).map_err(|e| StoryError::Package(e.to_string()))
}

/// The main project part, as the package relationships name it.
pub(crate) fn main_part(pkg: &Package) -> String {
    pkg.rels("")
        .list
        .iter()
        .find(|r| r.kind() == "main" && !r.external)
        .map_or_else(|| "story/story.xml".to_string(), |r| r.target.clone())
}

/// `Properties › AppVersion`: the version of the tool that saved the project.
pub(crate) fn app_version(pkg: &Package) -> Option<String> {
    soft_part(pkg, "docProps/app.xml")
        .and_then(|a| a.first::<AppVersion>().map(|v| v.text().trim().to_string()))
        .filter(|v| !v.is_empty())
}

/// The core properties' `title`. No sample carries a core properties part, so the
/// census and the model do not know it; it is read from the raw XML.
pub(crate) fn title(pkg: &Package) -> Option<String> {
    let rel = pkg
        .rels("")
        .list
        .into_iter()
        .find(|r| r.ty.ends_with("core-properties"))?;
    let core = crate::xml::parse(pkg.get(&rel.target)?).ok()?;
    let t = core.child_text("title")?.trim().to_string();
    (!t.is_empty()).then(|| t.chars().take(200).collect())
}
