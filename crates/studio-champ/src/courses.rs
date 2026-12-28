use serde::{Deserialize, Serialize};

/// A course id and the name shown to people. Reverse layouts have their own entry.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Course {
    pub id: String,
    pub name: String,
    pub reverse: bool,
}

// The manual's course list: id, name, and whether it has an `r_` layout.
const MANUAL: &[(&str, &str, bool)] = &[
    ("apricot_ps2", "Apricot Hill Raceway", true),
    ("autumn_ps2", "Autumn Ring", true),
    ("mini_ps2", "Autumn Ring Mini", true),
    ("20r60r_ps2", "Beginner Course", true),
    ("montecarlo_ps2", "Côte d'Azur", false),
    ("yosemite_dirt_ps2", "Cathedral Rocks trail Ⅰ", true),
    ("yosemite_dirt_short_ps2", "Cathedral Rocks trail Ⅱ", true),
    ("yosemite_dirt_mini_ps2", "Cathedral Rocks trail Ⅲ", true),
    ("nursnow_ps2", "Chamonix", true),
    ("valencia_ps2", "Circuit de la Comunitat Valenciana Ricardo Tormo", false),
    ("sarthe_old_ps2", "Circuit de la Sarthe 2", false),
    ("sarthe_ps2", "Circuit de la Sarthe 2005", false),
    ("assisi_ps2", "Citta di Aria", true),
    ("capri_ps2", "Costa di Amalfi", true),
    ("deepforest_ps2", "Deep Forest Raceway", true),
    ("yosemite_ps2", "El Capitan", true),
    ("new_fisco_ps2", "Fuji Speedway", false),
    ("fisco_ps2", "Fuji Speedway 90's", false),
    ("grandcanyon_ps2", "Grand Canyon", true),
    ("grandvalley_ps2", "Grand Valley", true),
    ("grandvalley_east_ps2", "Grand Valley East Section", true),
    ("highspeedring_ps2", "High Speed Ring", true),
    ("icerace_ps2", "Ice Arena", true),
    ("infineon_ps2", "Infineon Raceway", false),
    ("laguna_ps2", "Laguna Seca Speedway", false),
    ("midfield_ps2", "Midfield Raceway", true),
    ("kashiwa_ps2", "Motorland", true),
    ("newyork_ps2", "New York", true),
    ("nurburgring_ps2", "Nurburgring", false),
    ("paris_tarmac_ps2", "Opera Paris", true),
    ("seattle_ps2", "Seattle Circuit", true),
    ("seoul_ps2", "Seoul Central", true),
    ("suzuka_ps2", "Suzuka Circuit", false),
    ("suzuka_east_ps2", "Suzuka Circuit East Course", false),
    ("suzuka_west_ps2", "Suzuka Circuit West Course", false),
    ("smtsouth_ps2", "Swiss Alps", true),
    ("tahiti_maze_ps2", "Tahite Maze", true),
    ("testcourse_ps2", "Test Course", false),
    ("akasaka_ps2", "Tokyo R246", true),
    ("trialmt_ps2", "Trial Mountain", true),
    ("tsukuba_ps2", "Tsukuba Circuit", false),
    ("motegi_east_ps2", "Twin Ring Motegi East Short Course", false),
    ("motegi_ps2", "Twin Ring Motegi Road Course", false),
    ("oval_ps2", "Twin Ring Motegi Super Speedway", false),
    ("motegi_west_ps2", "Twin Ring Motegi West Short Course", false),
];

/// All normal and reverse course ids, with the manual's names for people.
pub fn courses() -> Vec<Course> {
    let mut out = Vec::with_capacity(MANUAL.len() * 2);
    for (id, name, has_reverse) in MANUAL {
        out.push(Course { id: (*id).into(), name: (*name).into(), reverse: false });
        if *has_reverse {
            out.push(Course { id: format!("r_{id}"), name: format!("{name} (reverse)"), reverse: true });
        }
    }
    out
}
