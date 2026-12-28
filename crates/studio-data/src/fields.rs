//! What the Studio knows about the game's car tables: the fields it can change and the part
//! tables it can take over whole from another car.

use serde::{Deserialize, Serialize};

/// The drive labels of `DRIVETRAIN.drivetrain_type`, in the game's own order
/// (the strings at 0x4984c0 of the game: FR, FF, 4WD, MR, RR).
pub const DRIVES: [&str; 5] = ["FR", "FF", "4WD", "MR", "RR"];

/// The drive labels in the order forms show them.
pub const DRIVE_CHOICES: [&str; 5] = ["FF", "FR", "MR", "RR", "4WD"];

/// One known value of a car the game has or a new car based on one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Field {
    /// The key in `data/cars.toml`.
    pub key: String,
    /// The name people see, in English.
    pub name: String,
    pub unit: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<i64>,
    /// Allowed texts instead of a number (for example the drive labels).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<String>,
}

impl Field {
    pub fn is_choice(&self) -> bool {
        !self.choices.is_empty()
    }
}

/// The known fields, in the order forms show them.
pub fn fields() -> Vec<Field> {
    let f = |key: &str, name: &str, unit: &str, min: i64, max: i64, choices: &[&str]| Field {
        key: key.to_string(),
        name: name.to_string(),
        unit: unit.to_string(),
        min: Some(min),
        max: Some(max),
        choices: choices.iter().map(|s| s.to_string()).collect(),
    };
    vec![
        f("price", "Price", "credits", 0, 100_000_000, &[]),
        f("year", "Year", "", 1880, 2100, &[]),
        f("power", "Power", "PS", 0, 65_535, &[]),
        f("weight", "Weight", "kg", 0, 65_535, &[]),
        Field {
            key: "drive".to_string(),
            name: "Drive".to_string(),
            unit: String::new(),
            min: None,
            max: None,
            choices: DRIVE_CHOICES.iter().map(|s| s.to_string()).collect(),
        },
    ]
}

/// A tuning-part table of a car that can be taken over whole from another car.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Part {
    /// The key in `[change.<car>.take]` or `[take]`, such as `gearbox`.
    pub key: String,
    /// The game's table, such as `GEAR`.
    pub table: String,
    /// The name people see, in English.
    pub name: String,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct PartDef {
    pub key: &'static str,
    pub table: &'static str,
    pub name: &'static str,
    /// Offset of this table's 64-bit code in a `DEFAULT_PARTS` row.
    pub offset: usize,
    /// False when the game has no rows in this table, so no car has one to take over.
    pub usable: bool,
}

/// All part tables of `DEFAULT_PARTS` (runtime/mod/tables/content.cpp, schemas/patches/specdb.json).
pub(crate) const PARTS: &[PartDef] = &[
    PartDef { key: "brakes", table: "BRAKE", name: "Brakes", offset: 0 , usable: true },
    PartDef { key: "brake_controller", table: "BRAKECONTROLLER", name: "Brake controller", offset: 8 , usable: true },
    PartDef { key: "suspension", table: "SUSPENSION", name: "Suspension", offset: 16 , usable: true },
    PartDef { key: "stability_control", table: "ASCC", name: "Stability control", offset: 24 , usable: true },
    PartDef { key: "traction_control", table: "TCSC", name: "Traction control", offset: 32 , usable: true },
    PartDef { key: "chassis", table: "CHASSIS", name: "Chassis", offset: 40 , usable: true },
    PartDef { key: "racing_modifications", table: "RACINGMODIFY", name: "Racing modifications", offset: 48 , usable: true },
    PartDef { key: "lightweight", table: "LIGHTWEIGHT", name: "Lightweight body", offset: 56 , usable: false },
    PartDef { key: "steering", table: "STEER", name: "Steering", offset: 64 , usable: true },
    PartDef { key: "drivetrain", table: "DRIVETRAIN", name: "Drivetrain", offset: 72 , usable: true },
    PartDef { key: "gearbox", table: "GEAR", name: "Gearbox", offset: 80 , usable: true },
    PartDef { key: "engine", table: "ENGINE", name: "Engine", offset: 88 , usable: true },
    PartDef { key: "na_tuning", table: "NATUNE", name: "Naturally aspirated tuning", offset: 96 , usable: false },
    PartDef { key: "turbo", table: "TURBINEKIT", name: "Turbo kit", offset: 104 , usable: true },
    PartDef { key: "port_polish", table: "PORTPOLISH", name: "Port polish", offset: 112 , usable: false },
    PartDef { key: "engine_balance", table: "ENGINEBALANCE", name: "Engine balance", offset: 120 , usable: false },
    PartDef { key: "displacement", table: "DISPLACEMENT", name: "Displacement", offset: 128 , usable: false },
    PartDef { key: "computer", table: "COMPUTER", name: "Computer", offset: 136 , usable: false },
    PartDef { key: "intercooler", table: "INTERCOOLER", name: "Intercooler", offset: 144 , usable: false },
    PartDef { key: "muffler", table: "MUFFLER", name: "Muffler", offset: 152 , usable: true },
    PartDef { key: "clutch", table: "CLUTCH", name: "Clutch", offset: 160 , usable: true },
    PartDef { key: "flywheel", table: "FLYWHEEL", name: "Flywheel", offset: 168 , usable: false },
    PartDef { key: "propeller_shaft", table: "PROPELLERSHAFT", name: "Propeller shaft", offset: 176 , usable: false },
    PartDef { key: "lsd", table: "LSD", name: "Limited-slip differential", offset: 184 , usable: true },
    PartDef { key: "front_tyres", table: "FRONTTIRE", name: "Front tyres", offset: 192 , usable: true },
    PartDef { key: "rear_tyres", table: "REARTIRE", name: "Rear tyres", offset: 200 , usable: true },
];

/// Every tuning-part table that can be taken over whole from another car.
pub fn part_tables() -> Vec<Part> {
    PARTS
        .iter()
        .filter(|p| p.usable)
        .map(|p| Part { key: p.key.to_string(), table: p.table.to_string(), name: p.name.to_string() })
        .collect()
}

pub(crate) fn part_def_by_key(key: &str) -> Option<&'static PartDef> {
    PARTS.iter().find(|p| p.usable && p.key == key)
}


pub fn drive_index(label: &str) -> Option<u8> {
    DRIVES.iter().position(|d| *d == label).map(|i| i as u8)
}

pub fn drive_label(index: u8) -> Option<&'static str> {
    DRIVES.get(index as usize).copied()
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum ValueKind {
    U8,
    U16,
    U32,
    Bytes(usize),
}

impl ValueKind {
    pub fn size(self) -> usize {
        match self {
            ValueKind::U8 => 1,
            ValueKind::U16 => 2,
            ValueKind::U32 => 4,
            ValueKind::Bytes(n) => n,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct TableField {
    pub name: &'static str,
    pub offset: usize,
    pub kind: ValueKind,
}

/// The fields of schemas/patches/specdb.json for the part tables that can be taken over.
/// Together they cover every byte of a row, so writing all of them replaces the row whole.
/// Tables the game has no rows in (see `usable: false`) are left out.
pub(crate) const TABLE_FIELDS: &[(&str, &[TableField])] = &[
    ("BRAKE", &[TableField { name: "f_00", offset: 0, kind: ValueKind::Bytes(6) }]),
    ("BRAKECONTROLLER", &[TableField { name: "f_00", offset: 0, kind: ValueKind::Bytes(11) }]),
    ("SUSPENSION", &[TableField { name: "f_00", offset: 0, kind: ValueKind::Bytes(147) }]),
    ("ASCC", &[TableField { name: "f_00", offset: 0, kind: ValueKind::Bytes(25) }]),
    ("TCSC", &[TableField { name: "f_00", offset: 0, kind: ValueKind::Bytes(11) }]),
    (
        "CHASSIS",
        &[
            TableField { name: "f_00", offset: 0, kind: ValueKind::U16 },
            TableField { name: "f_02", offset: 2, kind: ValueKind::U16 },
            TableField { name: "f_04", offset: 4, kind: ValueKind::Bytes(4) },
            TableField { name: "length", offset: 8, kind: ValueKind::U16 },
            TableField { name: "height", offset: 10, kind: ValueKind::U16 },
            TableField { name: "mass", offset: 12, kind: ValueKind::U16 },
            TableField { name: "f_0e", offset: 14, kind: ValueKind::Bytes(9) },
            TableField { name: "f_17", offset: 23, kind: ValueKind::U8 },
            TableField { name: "f_18", offset: 24, kind: ValueKind::Bytes(5) },
        ],
    ),
    (
        "RACINGMODIFY",
        &[
            TableField { name: "f_00", offset: 0, kind: ValueKind::Bytes(6) },
            TableField { name: "f_06", offset: 6, kind: ValueKind::U16 },
            TableField { name: "width", offset: 8, kind: ValueKind::U16 },
            TableField { name: "f_0a", offset: 10, kind: ValueKind::U8 },
            TableField { name: "f_0b", offset: 11, kind: ValueKind::Bytes(18) },
        ],
    ),
    ("STEER", &[TableField { name: "f_00", offset: 0, kind: ValueKind::Bytes(40) }]),
    (
        "DRIVETRAIN",
        &[
            TableField { name: "f_00", offset: 0, kind: ValueKind::Bytes(14) },
            TableField { name: "f_0e", offset: 14, kind: ValueKind::U8 },
            TableField { name: "drivetrain_present", offset: 15, kind: ValueKind::U8 },
            TableField { name: "drivetrain_type", offset: 16, kind: ValueKind::U8 },
            TableField { name: "f_11", offset: 17, kind: ValueKind::U8 },
            TableField { name: "f_12", offset: 18, kind: ValueKind::Bytes(3) },
        ],
    ),
    (
        "GEAR",
        &[
            TableField { name: "f_00", offset: 0, kind: ValueKind::Bytes(34) },
            TableField { name: "f_22", offset: 34, kind: ValueKind::U8 },
            TableField { name: "f_23", offset: 35, kind: ValueKind::U8 },
            TableField { name: "f_24", offset: 36, kind: ValueKind::U8 },
            TableField { name: "f_25", offset: 37, kind: ValueKind::Bytes(8) },
        ],
    ),
    (
        "ENGINE",
        &[
            TableField { name: "engine_sound_id", offset: 0, kind: ValueKind::U32 },
            TableField { name: "displacement_text_id", offset: 4, kind: ValueKind::U32 },
            TableField { name: "cylinder_layout_text_id", offset: 8, kind: ValueKind::U32 },
            TableField { name: "valve_text_id", offset: 12, kind: ValueKind::U32 },
            TableField { name: "aspiration_text_id", offset: 16, kind: ValueKind::U32 },
            TableField { name: "power_rpm_text_id", offset: 20, kind: ValueKind::U32 },
            TableField { name: "torque_rpm_text_id", offset: 24, kind: ValueKind::U32 },
            TableField { name: "f_1c", offset: 28, kind: ValueKind::Bytes(2) },
            TableField { name: "power_ps", offset: 30, kind: ValueKind::U16 },
            TableField { name: "torque", offset: 32, kind: ValueKind::U16 },
            TableField { name: "f_22", offset: 34, kind: ValueKind::Bytes(84) },
        ],
    ),
    ("TURBINEKIT", &[TableField { name: "f_00", offset: 0, kind: ValueKind::Bytes(18) }]),
    ("MUFFLER", &[TableField { name: "f_00", offset: 0, kind: ValueKind::Bytes(7) }]),
    ("CLUTCH", &[TableField { name: "f_00", offset: 0, kind: ValueKind::Bytes(8) }]),
    ("LSD", &[TableField { name: "f_00", offset: 0, kind: ValueKind::Bytes(27) }]),
    ("FRONTTIRE", &[TableField { name: "f_00", offset: 0, kind: ValueKind::Bytes(59) }]),
    ("REARTIRE", &[TableField { name: "f_00", offset: 0, kind: ValueKind::Bytes(57) }]),
];

pub(crate) fn table_fields(table: &str) -> Option<&'static [TableField]> {
    TABLE_FIELDS.iter().find(|(name, _)| *name == table).map(|(_, fields)| *fields)
}
