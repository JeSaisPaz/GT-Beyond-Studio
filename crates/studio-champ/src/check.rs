use std::collections::BTreeSet;
use std::ops::Range;

use toml_edit::{Document, Item, Table, Value};

use crate::{CarInfo, ChampionshipData, Lists, Problem, located};

#[derive(Clone, Copy)]
enum Segment {
    Key(&'static str),
    Index(usize),
}

#[derive(Clone, Copy)]
enum Node<'a> {
    Item(&'a Item),
    Table(&'a Table),
    Value(&'a Value),
}

impl<'a> Node<'a> {
    fn key(self, key: &'static str) -> Option<Self> {
        match self {
            Self::Item(Item::Table(table)) | Self::Table(table) => table.get(key).map(Self::Item),
            Self::Item(Item::Value(Value::InlineTable(table))) | Self::Value(Value::InlineTable(table)) => {
                table.get(key).map(Self::Value)
            }
            _ => None,
        }
    }

    fn index(self, index: usize) -> Option<Self> {
        match self {
            Self::Item(Item::ArrayOfTables(tables)) => tables.get(index).map(Self::Table),
            Self::Item(Item::Value(Value::Array(array))) | Self::Value(Value::Array(array)) => {
                array.get(index).map(Self::Value)
            }
            _ => None,
        }
    }

    fn span(self) -> Option<Range<usize>> {
        match self {
            Self::Item(item) => item.span(),
            Self::Table(table) => table.span(),
            Self::Value(value) => value.span(),
        }
    }
}

fn span_at(document: &Document<String>, path: &[Segment]) -> Option<Range<usize>> {
    let mut node = Node::Item(document.as_item());
    for segment in path {
        node = match segment {
            Segment::Key(key) => node.key(key)?,
            Segment::Index(index) => node.index(*index)?,
        };
    }
    node.span()
}

fn key_of(path: &[Segment]) -> Option<String> {
    if path.is_empty() {
        return None;
    }
    Some(path.iter().map(|segment| match segment {
        Segment::Key(key) => (*key).to_string(),
        Segment::Index(index) => index.to_string(),
    }).collect::<Vec<_>>().join("."))
}

fn at(
    data: &ChampionshipData,
    document: Option<&Document<String>>,
    path: &[Segment],
    place: &str,
    message: impl AsRef<str>,
) -> Problem {
    let span = document.and_then(|document| span_at(document, path));
    located(
        "E_CHAMP_VALID",
        format!("{place}: {}", message.as_ref()),
        data.file.as_deref(),
        data.source.as_deref().unwrap_or(""),
        span,
        key_of(path),
    )
}

fn valid_id(id: &str) -> bool {
    let bytes = id.as_bytes();
    if !(1..=32).contains(&bytes.len()) || !bytes[0].is_ascii_lowercase() && !bytes[0].is_ascii_digit() {
        return false;
    }
    bytes[1..].iter().all(|byte| {
        byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(*byte, b'_' | b'.' | b'-')
    })
}

fn car_named<'a>(cars: &'a [CarInfo], id: &str) -> Option<&'a CarInfo> {
    cars.iter().find(|car| car.id == id)
}

pub(crate) fn expanded_cars(data: &ChampionshipData, cars: &[CarInfo]) -> Vec<String> {
    let mut ids = BTreeSet::new();
    if let Some(given) = &data.entry.cars {
        ids.extend(given.iter().cloned());
    }
    if let Some(makers) = &data.entry.makers {
        let makers = makers.iter().map(String::as_str).collect::<BTreeSet<_>>();
        for car in cars {
            if makers.contains(car.maker.as_str()) {
                ids.insert(car.id.clone());
            }
        }
    }
    ids.into_iter().collect()
}

fn check_car<'a>(
    championship: &ChampionshipData,
    document: Option<&Document<String>>,
    lists: &Lists<'a>,
    path: &[Segment],
    place: &str,
    id: &str,
    diagnostics: &mut Vec<Problem>,
) -> Option<&'a CarInfo> {
    let cars = lists.cars?;
    if let Some(car) = car_named(cars, id) {
        return Some(car);
    }
    diagnostics.push(at(championship, document, path, place, format!("unknown car id '{id}'")));
    None
}

/// Check every rule of `defineChampionship`, its race rounds and the menu tile used to open it.
pub fn check(championship: &ChampionshipData, lists: &Lists) -> Vec<Problem> {
    check_tile(championship, lists, true)
}

fn check_tile(championship: &ChampionshipData, lists: &Lists, tile: bool) -> Vec<Problem> {
    let document = championship.source.as_deref().and_then(|source| source.parse::<Document<String>>().ok());
    validate(championship, document.as_ref(), lists, tile)
}

fn validate(championship: &ChampionshipData, document: Option<&Document<String>>, lists: &Lists, tile: bool) -> Vec<Problem> {
    let data = championship;
    let mut diagnostics = Vec::new();

    if !valid_id(championship.id()) {
        diagnostics.push(at(
            championship,
            document,
            &[],
            "championship id",
            "the file name must match [a-z0-9][a-z0-9_.-]{0,31}",
        ));
    }
    if data.name.is_empty() {
        diagnostics.push(at(championship, document, &[Segment::Key("name")], "name", "must not be empty"));
    } else {
        if data.name.len() > 64 {
            diagnostics.push(at(
                championship,
                document,
                &[Segment::Key("name")],
                "name",
                "must be at most 64 bytes for the championship",
            ));
        }
        if tile && data.name.len() > 32 {
            diagnostics.push(at(
                championship,
                document,
                &[Segment::Key("name")],
                "menu tile title",
                "must be at most 32 bytes",
            ));
        }
        if tile && data.name.bytes().all(|byte| matches!(byte, b' ' | b'\t' | b'\n' | b'\r')) {
            diagnostics.push(at(
                championship,
                document,
                &[Segment::Key("name")],
                "menu tile title",
                "must contain a character other than whitespace",
            ));
        }
    }
    if tile {
        if let Some(description) = &data.description {
            if description.len() > 40 {
                diagnostics.push(at(
                    championship,
                    document,
                    &[Segment::Key("description")],
                    "menu tile subtitle",
                    "must be at most 40 bytes",
                ));
            }
        }
    }
    if tile {
        if let Some(picture) = &data.picture {
            if !valid_id(picture) {
                diagnostics.push(at(
                    championship,
                    document,
                    &[Segment::Key("picture")],
                    "picture",
                    "must match [a-z0-9][a-z0-9_.-]{0,31}",
                ));
            } else if let Some(pictures) = lists.pictures {
                if !pictures.iter().any(|known| known == picture) {
                    diagnostics.push(at(
                        championship,
                        document,
                        &[Segment::Key("picture")],
                        "picture",
                        format!("the mod has no picture '{picture}'"),
                    ));
                }
            } else {
                diagnostics.push(at(
                    championship,
                    document,
                    &[Segment::Key("picture")],
                    "picture",
                    format!("a picture list is needed to check '{picture}'"),
                ));
            }
        }
    }

    if data.drivers.len() > 3 {
        diagnostics.push(at(
            championship,
            document,
            &[Segment::Key("drivers")],
            "drivers",
            "must be a list of at most 3 names",
        ));
    }
    for (index, driver) in data.drivers.iter().enumerate() {
        if !(1..=31).contains(&driver.len()) {
            diagnostics.push(at(
                championship,
                document,
                &[Segment::Key("drivers"), Segment::Index(index)],
                &format!("driver {}", index + 1),
                "name must be a text of 1 to 31 bytes",
            ));
        }
    }
    if let Some(fee) = data.entry_fee {
        if !(0..=99_000_000).contains(&fee) {
            diagnostics.push(at(
                championship,
                document,
                &[Segment::Key("entry_fee")],
                "entry fee",
                "must be a whole number from 0 to 99000000",
            ));
        }
    }

    if !(1..=30).contains(&data.rounds.len()) {
        diagnostics.push(at(
            championship,
            document,
            &[Segment::Key("rounds")],
            "rounds",
            "must be a list of 1 to 30 races",
        ));
    }
    for (round_index, round) in data.rounds.iter().enumerate() {
        let round_path = [Segment::Key("rounds"), Segment::Index(round_index)];
        let place = format!("round {}", round_index + 1);
        let course_id = if round.reverse { format!("r_{}", round.course) } else { round.course.clone() };
        if !lists.courses.iter().any(|known| known == &course_id) {
            let mut path = round_path.to_vec();
            path.push(Segment::Key("course"));
            diagnostics.push(at(
                championship,
                document,
                &path,
                &place,
                format!("unknown course id '{course_id}'"),
            ));
        }
        if !(1..=99).contains(&round.laps) {
            let mut path = round_path.to_vec();
            path.push(Segment::Key("laps"));
            diagnostics.push(at(
                championship,
                document,
                &path,
                &place,
                "laps must be a whole number from 1 to 99",
            ));
        }
        if let Some(car) = &round.player_car {
            let mut path = round_path.to_vec();
            path.push(Segment::Key("player_car"));
            check_car(championship, document, lists, &path, &place, car, &mut diagnostics);
        }
        if round.opponents.len() > 3 {
            let mut path = round_path.to_vec();
            path.push(Segment::Key("opponents"));
            diagnostics.push(at(
                championship,
                document,
                &path,
                &place,
                "opponents must be a list of at most 3",
            ));
        }
        for (opponent_index, opponent) in round.opponents.iter().enumerate() {
            let opponent_place = format!("{place}, opponent {}", opponent_index + 1);
            let mut base = round_path.to_vec();
            base.push(Segment::Key("opponents"));
            base.push(Segment::Index(opponent_index));
            let mut path = base.clone();
            path.push(Segment::Key("car"));
            let known = check_car(
                championship,
                document,
                lists,
                &path,
                &opponent_place,
                &opponent.car,
                &mut diagnostics,
            );
            if !(0..=100).contains(&opponent.skill) {
                let mut path = base.clone();
                path.push(Segment::Key("skill"));
                diagnostics.push(at(
                    championship,
                    document,
                    &path,
                    &opponent_place,
                    "skill must be a whole number from 0 to 100",
                ));
            }
            if let (Some(colour), Some(car)) = (opponent.colour, known) {
                let valid = colour >= 0 && colour < i64::from(car.colours);
                if !valid {
                    let mut path = base.clone();
                    path.push(Segment::Key("colour"));
                    let message = if car.colours == 0 {
                        format!("car '{}' has no colours in the car list", car.id)
                    } else {
                        format!("colour must be a whole number from 0 to {} for car '{}'", car.colours - 1, car.id)
                    };
                    diagnostics.push(at(championship, document, &path, &opponent_place, message));
                }
            }
        }
    }

    if !(1..=4).contains(&data.points.len()) {
        diagnostics.push(at(
            championship,
            document,
            &[Segment::Key("points")],
            "points",
            "must be a list of 1 to 4",
        ));
    }
    for (index, points) in data.points.iter().enumerate() {
        if !(0..=100_000).contains(points) {
            diagnostics.push(at(
                championship,
                document,
                &[Segment::Key("points"), Segment::Index(index)],
                &format!("points for place {}", index + 1),
                "must be a whole number from 0 to 100000",
            ));
        }
    }
    if data.prizes.len() > 4 {
        diagnostics.push(at(
            championship,
            document,
            &[Segment::Key("prizes")],
            "prizes",
            "must be a list of at most 4",
        ));
    }
    for (index, prize) in data.prizes.iter().enumerate() {
        let base = [Segment::Key("prizes"), Segment::Index(index)];
        let place = format!("prize for place {}", index + 1);
        if let Some(credits) = prize.credits {
            if !(0..=99_000_000).contains(&credits) {
                let mut path = base.to_vec();
                path.push(Segment::Key("credits"));
                diagnostics.push(at(
                    championship,
                    document,
                    &path,
                    &place,
                    "credits must be a whole number from 0 to 99000000",
                ));
            }
        }
        if let Some(car) = &prize.car {
            let mut path = base.to_vec();
            path.push(Segment::Key("car"));
            check_car(championship, document, lists, &path, &place, car, &mut diagnostics);
        }
    }

    if let Some(power) = data.entry.max_power_ps {
        if !(1..=9999).contains(&power) {
            diagnostics.push(at(
                championship,
                document,
                &[Segment::Key("entry"), Segment::Key("max_power_ps")],
                "entry power limit",
                "must be a whole number from 1 to 9999",
            ));
        }
    }
    if let Some(cars) = &data.entry.cars {
        for (index, id) in cars.iter().enumerate() {
            check_car(
                championship,
                document,
                lists,
                &[Segment::Key("entry"), Segment::Key("cars"), Segment::Index(index)],
                &format!("entry car {}", index + 1),
                id,
                &mut diagnostics,
            );
        }
    }
    if let Some(makers) = &data.entry.makers {
        if let Some(cars) = lists.cars {
            let known = cars.iter().map(|car| car.maker.as_str()).collect::<BTreeSet<_>>();
            for (index, maker) in makers.iter().enumerate() {
                if !known.contains(maker.as_str()) {
                    diagnostics.push(at(
                        championship,
                        document,
                        &[Segment::Key("entry"), Segment::Key("makers"), Segment::Index(index)],
                        &format!("entry maker {}", index + 1),
                        format!("maker '{maker}' is not in the car list"),
                    ));
                }
            }
        }
    }
    if let Some(cars) = lists.cars {
        if data.entry.cars.is_some() || data.entry.makers.is_some() {
            let selected = expanded_cars(data, cars).len();
            if selected == 0 || selected > 500 {
                let field = if data.entry.makers.is_some() { "makers" } else { "cars" };
                let message = if selected == 0 {
                    "the car and maker lists must select at least one car".to_string()
                } else {
                    format!("the car and maker lists select {selected} cars; allowed.cars holds at most 500")
                };
                diagnostics.push(at(
                    championship,
                    document,
                    &[Segment::Key("entry"), Segment::Key(field)],
                    "entry cars",
                    message,
                ));
            }
        }
    }

    let uses_cars = data.entry.cars.is_some()
        || data.entry.makers.is_some()
        || data.prizes.iter().any(|prize| prize.car.is_some())
        || data.rounds.iter().any(|round| round.player_car.is_some() || !round.opponents.is_empty());
    if uses_cars && lists.cars.is_none() {
        diagnostics.push(at(
            championship,
            document,
            &[],
            "car list",
            "a car list is needed to check car ids and expand makers",
        ));
    }
    diagnostics
}

fn bare(data: &ChampionshipData, code: &str, message: impl Into<String>, key: Option<String>) -> Problem {
    let mut problem = Problem::new(code, message);
    problem.file = data.file.clone();
    problem.key = key;
    problem
}

/// Check a whole mod, including duplicate ids and the championship limit.
pub fn check_all(championships: &[ChampionshipData], lists: &Lists) -> Vec<Problem> {
    let mut errors = Vec::new();
    let mut seen = BTreeSet::new();
    for (index, data) in championships.iter().enumerate() {
        if index == 16 {
            errors.push(bare(data, "E_CHAMP_LIMIT", "championships: a mod has at most 16", None));
        }
        if !seen.insert(data.id.as_str()) {
            errors.push(bare(data, "E_CHAMP_DUPLICATE", format!("duplicate championship id '{}'", data.id), Some("id".into())));
        }
        errors.extend(check_tile(data, lists, index < 8));
    }
    errors
}
