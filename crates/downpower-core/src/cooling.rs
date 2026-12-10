//! How each reactor is cooled (DESIGN.md Decisions 48 to 50): EIA-860's cooling-type and
//! water-type codes, and the five groups `/environment` compares, by where a plant's waste heat
//! goes.

use serde::{Deserialize, Serialize};

/// An EIA-860 cooling-type code (`LayoutY2025.xlsx`, Reference Table 19). `OF` and `OS` are the
/// fresh- and saltwater once-through codes EIA used before `ON` replaced both in 2012.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum CoolingType {
    /// `DC`
    Dry,
    /// `HRC`: a pond or canal with dry cooling.
    HybridPond,
    /// `HRF`: a forced-draft tower with dry cooling.
    HybridForcedDraft,
    /// `HRI`: an induced-draft tower with dry cooling.
    HybridInducedDraft,
    /// `OC`: once-through, with cooling ponds.
    OnceThroughPond,
    /// `ON`: once-through, without cooling ponds.
    OnceThrough,
    /// `OF`: once-through, fresh water (before 2012).
    OnceThroughFresh,
    /// `OS`: once-through, saline water (before 2012).
    OnceThroughSaline,
    /// `RC`: recirculating, with ponds or canals.
    RecirculatingPond,
    /// `RF`: recirculating, with forced-draft towers.
    ForcedDraftTower,
    /// `RI`: recirculating, with induced-draft towers.
    InducedDraftTower,
    /// `RN`: recirculating, with natural-draft towers.
    NaturalDraftTower,
    /// `HT`: helper towers.
    HelperTower,
    /// `OT`
    Other,
}

impl CoolingType {
    pub const ALL: [Self; 14] = [
        Self::Dry,
        Self::HybridPond,
        Self::HybridForcedDraft,
        Self::HybridInducedDraft,
        Self::OnceThroughPond,
        Self::OnceThrough,
        Self::OnceThroughFresh,
        Self::OnceThroughSaline,
        Self::RecirculatingPond,
        Self::ForcedDraftTower,
        Self::InducedDraftTower,
        Self::NaturalDraftTower,
        Self::HelperTower,
        Self::Other,
    ];

    /// EIA's code.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Dry => "DC",
            Self::HybridPond => "HRC",
            Self::HybridForcedDraft => "HRF",
            Self::HybridInducedDraft => "HRI",
            Self::OnceThroughPond => "OC",
            Self::OnceThrough => "ON",
            Self::OnceThroughFresh => "OF",
            Self::OnceThroughSaline => "OS",
            Self::RecirculatingPond => "RC",
            Self::ForcedDraftTower => "RF",
            Self::InducedDraftTower => "RI",
            Self::NaturalDraftTower => "RN",
            Self::HelperTower => "HT",
            Self::Other => "OT",
        }
    }

    /// The type EIA's `code` names.
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.code() == code)
    }

    const fn once_through(self) -> bool {
        matches!(self, Self::OnceThrough | Self::OnceThroughPond | Self::OnceThroughFresh | Self::OnceThroughSaline)
    }

    const fn tower(self) -> bool {
        matches!(self, Self::NaturalDraftTower | Self::InducedDraftTower | Self::ForcedDraftTower)
    }
}

/// EIA-860's water type code (`LayoutY2025.xlsx`, Reference Table 22).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WaterType {
    /// `FR`
    Fresh,
    /// `SA`
    Saline,
    /// `BR`
    Brackish,
    /// `BE`: reclaimed water, such as treated sewage.
    Reclaimed,
    /// `OT`
    Other,
}

impl WaterType {
    pub const ALL: [Self; 5] = [Self::Fresh, Self::Saline, Self::Brackish, Self::Reclaimed, Self::Other];

    /// EIA's code.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Fresh => "FR",
            Self::Saline => "SA",
            Self::Brackish => "BR",
            Self::Reclaimed => "BE",
            Self::Other => "OT",
        }
    }

    /// The type EIA's `code` names.
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|water| water.code() == code)
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Fresh => "fresh",
            Self::Saline => "saline",
            Self::Brackish => "brackish",
            Self::Reclaimed => "reclaimed",
            Self::Other => "other",
        }
    }
}

/// Where a plant's waste heat goes (Decision 49).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Group {
    /// Once-through cooling, no towers, on saline or brackish water.
    OnceThroughSea,
    /// Once-through cooling, no towers, on fresh or reclaimed water.
    OnceThroughRiver,
    /// Once-through cooling with helper towers, which cool the discharge in summer.
    HelperTowers,
    /// Recirculating through a pond, lake or canal.
    Pond,
    /// Recirculating through cooling towers.
    Tower,
}

impl Group {
    /// The order the charts list groups in. It is also the order their colors were validated in
    /// as neighbors (`style/_groups.scss`), so it changes only with them.
    pub const ALL: [Self; 5] = [Self::OnceThroughSea, Self::OnceThroughRiver, Self::HelperTowers, Self::Pond, Self::Tower];

    /// The group's slot in a per-group array, in [`Group::ALL`]'s order.
    #[must_use]
    pub const fn index(self) -> usize {
        self as usize
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::OnceThroughSea => "Once-through, sea or estuary",
            Self::OnceThroughRiver => "Once-through, river or lake",
            Self::HelperTowers => "Once-through with helper towers",
            Self::Pond => "Pond, lake or canal",
            Self::Tower => "Cooling tower",
        }
    }

    /// The value as the API writes it; the styles write it with hyphens (`style/_groups.scss`).
    #[must_use]
    pub const fn slug(self) -> &'static str {
        match self {
            Self::OnceThroughSea => "once_through_sea",
            Self::OnceThroughRiver => "once_through_river",
            Self::HelperTowers => "helper_towers",
            Self::Pond => "pond",
            Self::Tower => "tower",
        }
    }

    /// The group of a unit whose cooling systems carry `types` on `water`, or `None` for a
    /// combination no group describes (dry or hybrid cooling, `OT` alone, once-through on water
    /// EIA calls other).
    #[must_use]
    pub fn of(types: &[CoolingType], water: WaterType) -> Option<Self> {
        let any = |test: fn(CoolingType) -> bool| types.iter().any(|&kind| test(kind));
        // Any second system beside once-through cooling is a helper: Browns Ferry, Sequoyah and
        // Monticello file theirs as `OT`.
        let helper = |kind: CoolingType| kind.tower() || matches!(kind, CoolingType::HelperTower | CoolingType::Other | CoolingType::RecirculatingPond);
        if any(CoolingType::once_through) {
            if types.iter().any(|&kind| !kind.once_through() && helper(kind)) {
                return Some(Self::HelperTowers);
            }
            return match water {
                WaterType::Saline | WaterType::Brackish => Some(Self::OnceThroughSea),
                WaterType::Fresh | WaterType::Reclaimed => Some(Self::OnceThroughRiver),
                WaterType::Other => None,
            };
        }
        if any(|kind| kind == CoolingType::RecirculatingPond) {
            return Some(Self::Pond);
        }
        any(CoolingType::tower).then_some(Self::Tower)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    fn types(codes: &str) -> Vec<CoolingType> {
        codes.split('+').map(|code| CoolingType::from_code(code).unwrap()).collect()
    }

    #[test]
    fn codes_round_trip() {
        for kind in CoolingType::ALL {
            assert_eq!(CoolingType::from_code(kind.code()), Some(kind));
        }
        for water in WaterType::ALL {
            assert_eq!(WaterType::from_code(water.code()), Some(water));
        }
        assert_eq!(CoolingType::from_code("XX"), None);
        assert_eq!(WaterType::from_code("fr"), None);
    }

    #[test]
    fn once_through_splits_on_salt_water() {
        for (codes, water, group) in [
            ("ON", WaterType::Saline, Group::OnceThroughSea),
            ("ON", WaterType::Brackish, Group::OnceThroughSea),
            ("OS", WaterType::Saline, Group::OnceThroughSea),
            ("ON", WaterType::Fresh, Group::OnceThroughRiver),
            ("OF", WaterType::Fresh, Group::OnceThroughRiver),
            ("ON", WaterType::Reclaimed, Group::OnceThroughRiver),
        ] {
            assert_eq!(Group::of(&types(codes), water), Some(group), "{codes} on {water:?}");
        }
    }

    #[test]
    fn once_through_with_any_tower_or_other_system_is_helper_towers() {
        // Browns Ferry, Sequoyah and Monticello file their helper towers as `OT`; Dresden's
        // once-through runs through a pond and canal too.
        for codes in ["ON+OT", "ON+HT", "ON+RI", "ON+RF", "OC+RC+HT", "OF+OT"] {
            assert_eq!(Group::of(&types(codes), WaterType::Fresh), Some(Group::HelperTowers), "{codes}");
        }
    }

    #[test]
    fn recirculating_plants_go_by_pond_then_tower() {
        for (codes, group) in [
            ("RC", Group::Pond),
            ("RC+HT", Group::Pond),
            ("RN", Group::Tower),
            ("RI", Group::Tower),
            ("RF", Group::Tower),
            ("RN+OT", Group::Tower),
            ("RN+RI", Group::Tower),
            ("RI+OT", Group::Tower),
        ] {
            assert_eq!(Group::of(&types(codes), WaterType::Fresh), Some(group), "{codes}");
            assert_eq!(Group::of(&types(codes), WaterType::Saline), Some(group), "{codes} on salt water");
        }
    }

    #[test]
    fn some_combinations_have_no_group() {
        for (codes, water) in [
            ("DC", WaterType::Fresh),
            ("HRF", WaterType::Fresh),
            ("OT", WaterType::Fresh),
            ("HT", WaterType::Fresh),
            ("ON", WaterType::Other),
        ] {
            assert_eq!(Group::of(&types(codes), water), None, "{codes} on {water:?}");
        }
        assert_eq!(Group::of(&[], WaterType::Fresh), None);
    }

    /// The group colors were validated as neighbors in [`Group::ALL`]'s order, so the stylesheet
    /// lists them in it, one token and one class per group.
    #[test]
    fn the_palette_follows_the_groups_order() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../style/_groups.scss");
        let styles = std::fs::read_to_string(path).expect("style/_groups.scss");
        let expected: Vec<String> = Group::ALL.iter().map(|group| group.slug().replace('_', "-")).collect();

        let tokens: Vec<&str> = styles.lines().filter_map(|line| line.trim().strip_prefix("--group-")?.split_once(':')).map(|(name, _)| name).collect();
        assert_eq!(tokens, expected, "the --group-* tokens");

        let list = styles.lines().find_map(|line| line.strip_prefix("$groups:")).expect("a $groups list");
        let classes: Vec<&str> = list.trim().trim_end_matches(';').split(',').map(str::trim).collect();
        assert_eq!(classes, expected, "the $groups list");
    }
}
