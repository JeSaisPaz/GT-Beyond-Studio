use studio_champ::{CarInfo, ChampionshipData, Lists, courses, check, parse, permissions, render, to_script};

const SOURCE: &str = "# keep this comment\nname = \"Old\" # keep this too\ndescription = \"Description\"\npicture = \"cup\"\npoints = [10, 6]\n\n[entry]\nmakers = [\"honda\"]\n\n[[rounds]]\ncourse = \"autumn_ps2\"\nlaps = 1\n\n[[rounds.opponents]]\ncar = \"s2000_99\"\nskill = 50\n\n[[prizes]]\ncredits = 100\n";

#[test]
fn inline_rounds_keep_their_comments_when_rendered() {
    let source = "name = \"Cup\"\npoints = [10]\nrounds = [{ course = \"autumn_ps2\", laps = 1, opponents = [] }] # rounds note\nprizes = []\n";
    let mut data = parse(source).unwrap();
    data.rounds[0].laps = 3;
    let rendered = render(source, &data);
    assert!(rendered.contains("laps = 3"));
    assert!(rendered.contains("# rounds note"));
    assert_eq!(parse(&rendered).unwrap(), data);
}

#[test]
fn nested_comments_and_order_survive_typed_edits() {
    let source = r#"# root note
name = "Cup"
points = [10, 6] # points note

[[rounds]]
course = "autumn_ps2" # course note
laps = 1

[[rounds.opponents]]
car = "s2000_99"
skill = 50 # skill note

[[prizes]]
credits = 100
"#;
    let mut data = parse(source).unwrap();
    data.points = vec![10, 6, 4];
    data.rounds[0].course = "tsukuba_ps2".into();
    data.rounds[0].laps = 2;
    data.rounds[0].opponents[0].skill = 60;
    let rendered = render(source, &data);
    assert!(rendered.contains("# root note"));
    assert!(rendered.contains("points = [10, 6, 4] # points note"));
    assert!(rendered.contains("course = \"tsukuba_ps2\" # course note"));
    assert!(rendered.contains("skill = 60 # skill note"));
    assert!(rendered.find("points").unwrap() < rendered.find("course").unwrap());
    assert_eq!(parse(&rendered).unwrap(), data);
}

#[test]
fn new_text_has_no_unneeded_default_fields() {
    let mut data = parse("name = \"Cup\"\npoints = [10]\nrounds = [{ course = \"autumn_ps2\", laps = 1, opponents = [] }]\n").unwrap();
    data.id = "cup".into();
    let rendered = render("", &data);
    assert!(!rendered.contains("drivers"));
    assert!(!rendered.contains("repeat"));
    assert!(!rendered.contains("[entry]"));
    let mut reparsed = parse(&rendered).unwrap();
    reparsed.id = data.id.clone();
    assert_eq!(reparsed, data);
}

#[test]
fn direct_parse_enforces_the_size_limit() {
    let errors = parse(&"x".repeat(1024 * 1024 + 1)).unwrap_err();
    assert!(errors[0].message.contains("1 MiB"), "{errors:?}");
}

#[test]
fn schema_errors_use_plain_words() {
    let errors = parse("name = \"Cup\"\npoints = [10]\nrounds = [{ course = \"autumn_ps2\", laps = \"two\", opponents = [] }]\n").unwrap_err();
    assert!(errors[0].message.contains("wrong type"), "{errors:?}");
    assert!(!errors[0].message.contains("i64"), "{errors:?}");

    let errors = parse("name = \"Cup\"\n").unwrap_err();
    assert!(errors[0].message.contains("required field"), "{errors:?}");
}

#[test]
fn text_json_and_script_contract() {
    let mut data = parse(SOURCE).unwrap();
    assert_eq!(data.id, "");
    data.id = "cup".into();
    let cars = vec![CarInfo { id: "s2000_99".into(), maker: "honda".into(), colours: 2 }];
    let courses = courses().into_iter().map(|course| course.id).collect::<Vec<_>>();
    let pictures = vec!["cup".to_string()];
    let lists = Lists { cars: Some(&cars), courses: &courses, pictures: Some(&pictures) };
    assert_eq!(check(&data, &lists), Vec::new());

    data.name = "New".into();
    data.rounds[0].laps = 2;
    let rendered = render(SOURCE, &data);
    assert!(rendered.starts_with("# keep this comment\nname = \"New\" # keep this too\n"));
    assert!(rendered.contains("laps = 2"));
    let mut reparsed = parse(&rendered).unwrap();
    reparsed.id = data.id.clone();
    assert_eq!(reparsed, data);

    let json = serde_json::to_string(&data).unwrap();
    assert!(!json.contains("source"));
    let from_json: ChampionshipData = serde_json::from_str(&json).unwrap();
    assert_eq!(from_json, data);

    let script = to_script(&[data.clone()], &lists);
    assert!(script.contains("export function main(): void {"));
    assert!(permissions(&[data]).is_empty());
}
