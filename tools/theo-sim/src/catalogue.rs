//! Seed data for each simulator scenario.

use crate::backend::{Download, Episode, Published, Scenario, Show, UNDATED};

/// Returns the shows and episodes a scenario starts with.
///
/// `EmptyLibrary` and `NoCard` have none; every other scenario shares one
/// French catalogue.
#[must_use]
pub fn seed(scenario: Scenario) -> (Vec<Show>, Vec<Episode>) {
    match scenario {
        Scenario::EmptyLibrary | Scenario::NoCard => (Vec::new(), Vec::new()),
        _ => (shows(), episodes()),
    }
}

fn shows() -> Vec<Show> {
    [
        (1, "Le Rendez-vous Tech", [0x2d, 0x6c, 0xdf]),
        (2, "Histoires de Science", [0x3f, 0xa3, 0x6b]),
        (3, "Cuisine et Terroir", [0xd9, 0x7a, 0x2b]),
        (4, "Le Journal du Soir", [0xb3, 0x3f, 0x62]),
    ]
    .into_iter()
    .map(|(id, title, cover_rgb)| Show {
        id,
        title: title.into(),
        cover_rgb,
    })
    .collect()
}

fn ep(
    id: u32,
    show_id: u32,
    title: &str,
    minutes: u32,
    position_s: u32,
    download: Download,
    published: Published,
) -> Episode {
    Episode {
        id,
        show_id,
        title: title.into(),
        duration_s: minutes * 60,
        position_s,
        played: false,
        download,
        published,
    }
}

/// Show 1 spans two years and undated episodes, show 2 two months of one
/// year, shows 3 and 4 a single month (t-286). Show 2 has more unread
/// episodes than its download window: 203 stays off the pod (t-474, t-499).
fn episodes() -> Vec<Episode> {
    use Download::{Downloaded, Downloading, Queued};
    vec![
        ep(
            101,
            1,
            "Rust sur microcontrôleur",
            24,
            0,
            Downloaded,
            (2026, 12),
        ),
        ep(
            102,
            1,
            "Écrans AMOLED en détail",
            31,
            600,
            Downloaded,
            (2026, 11),
        ),
        ep(
            103,
            1,
            "Le Wi-Fi de poche",
            18,
            0,
            Downloading(10),
            (2026, 11),
        ),
        ep(
            104,
            1,
            "Batteries : le grand débat",
            45,
            0,
            Queued,
            (2025, 6),
        ),
        ep(105, 1, "Mémoire et fragmentation", 9, 0, Queued, UNDATED),
        ep(
            201,
            2,
            "Pourquoi le ciel est bleu",
            28,
            0,
            Downloaded,
            (2026, 11),
        ),
        ep(202, 2, "Les volcans d'Auvergne", 33, 0, Queued, (2026, 11)),
        ep(203, 2, "Histoire des marées", 40, 0, Queued, (2026, 9)),
        ep(204, 2, "Le cerveau des pieuvres", 22, 0, Queued, (2026, 9)),
        ep(205, 2, "La lumière des lucioles", 17, 0, Queued, (2026, 9)),
        ep(206, 2, "Le chant des baleines", 29, 0, Queued, (2026, 9)),
        ep(207, 2, "Les aurores boréales", 21, 0, Queued, (2026, 9)),
        ep(208, 2, "La migration des oiseaux", 25, 0, Queued, (2026, 9)),
        ep(209, 2, "Le sommeil des plantes", 18, 0, Queued, (2026, 9)),
        ep(210, 2, "Les étoiles à neutrons", 31, 0, Queued, (2026, 9)),
        ep(211, 2, "La mémoire de l'eau", 23, 0, Queued, (2026, 9)),
        ep(
            301,
            3,
            "Le secret du cassoulet",
            15,
            0,
            Downloaded,
            (2026, 12),
        ),
        ep(302, 3, "Fromages de montagne", 19, 0, Queued, (2026, 12)),
        ep(303, 3, "Le pain au levain", 26, 0, Queued, (2026, 12)),
        ep(401, 4, "Édition du matin", 8, 0, Downloaded, (2026, 12)),
        ep(402, 4, "Revue de presse", 11, 0, Queued, (2026, 12)),
        ep(403, 4, "Chronique économique", 14, 0, Queued, (2026, 12)),
        ep(404, 4, "Grand entretien", 35, 0, Queued, (2026, 12)),
    ]
}

#[cfg(test)]
#[path = "catalogue_tests.rs"]
mod catalogue_tests;
