use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use studio_menus::{check, layout, load, parse, parts, permissions, render, save, tiles, to_script, try_to_script, ItemKind, RectPart};

static NEXT: AtomicUsize = AtomicUsize::new(0);

fn temp_dir() -> PathBuf {
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("studio-menus-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn page(name: &str, text: &str) -> studio_menus::Page {
    let dir = temp_dir();
    let path = dir.join(format!("{name}.toml"));
    std::fs::write(&path, text).unwrap();
    let loaded = load(&path).unwrap();
    let _ = std::fs::remove_dir_all(dir);
    loaded.page
}

fn one_item(kind: &str, fields: &str) -> studio_menus::Page {
    page(
        "test",
        &format!("title = \"Test\"\n[tile]\nid = \"test\"\ntitle = \"Test\"\n[[items]]\nkind = \"{kind}\"\n{fields}"),
    )
}

fn all_pages() -> Vec<studio_menus::Page> {
    vec![
        page(
            "main",
            r##"title = "Main \"quoted\" \\ café 日本"
background = "dark"
columns = 2
help = "Choose an item"
[tile]
id = "main"
title = "Main"
subtitle = "Every item"
picture = "logo"
[[items]]
kind = "button"
id = "open"
text = "Open details"
value = "Now"
picture = "logo"
[items.action]
kind = "open_page"
page = "details"
[[items]]
kind = "toggle"
id = "enabled"
text = "Enabled"
on = true
[items.action]
kind = "set_switch"
key = "enabled"
[[items]]
kind = "choice"
id = "plan"
text = "Plan"
options = ["A", "B"]
index = 1
[items.action]
kind = "set_number"
key = "plan"
[[items]]
kind = "slider"
id = "wing"
text = "Wing"
min = 0.0
max = 10.0
step = 0.5
value = 5.0
unit = " %"
[items.action]
kind = "set_number"
key = "wing"
[[items]]
kind = "input"
id = "driver"
text = "Driver"
value = "Ada"
max_length = 12
[items.action]
kind = "message"
text = "Line one\nLine \"two\" \\ café 日本 😀"
[[items]]
kind = "label"
id = "label"
text = "First line\nSecond line"
[[items]]
kind = "heading"
id = "heading"
text = "Heading"
[[items]]
kind = "gap"
id = "gap"
[[items]]
kind = "picture"
id = "picture"
picture = "logo"
width = 200
height = 100
[[items]]
kind = "progress"
id = "progress"
text = "Progress"
value = 2.0
max = 10.0
[[items]]
kind = "table"
id = "table"
text = "Laps"
head = ["Lap", "Time"]
rows = [["1", "1'24.102"], ["2", "1'23.456"]]
marked = 1
[items.action]
kind = "set_number"
key = "row"
[[items]]
kind = "cars"
id = "cars"
text = "Cars"
cars = ["ac_427_sc_66", "s2000_99"]
[items.action]
kind = "race"
car = "ac_427_sc_66"
course = "autumn_ps2"
laps = 2
[[items]]
kind = "canvas"
id = "canvas"
width = 440
height = 100
[[items.draw]]
shape = "text"
x = 4.0
y = 4.0
text = "Canvas café"
size = 16
colour = "#ffffff"
align = "left"
[[items.draw]]
shape = "rect"
x = 0.0
y = 24.0
width = 100.0
height = 20.0
colour = "#12345678"
[[items.draw]]
shape = "picture"
x = 120.0
y = 24.0
width = 40.0
height = 40.0
picture = "logo"
opacity = 0.5
[[items]]
kind = "seek"
id = "seek"
help = "Seek"
value = 2.0
max = 10.0
step = 1.0
left = "0:02"
right = "0:10"
[items.action]
kind = "sound"
name = "sounds/beep.ogg"
volume = 0.5
[[items]]
kind = "icons"
id = "icons"
help = "Icons"
large = true
[[items.buttons]]
id = "close"
picture = "logo"
help = "Close"
[items.action]
kind = "close"
"##,
        ),
        page(
            "details",
            r#"title = "Details"
[tile]
id = "details"
title = "Details"
[[items]]
kind = "button"
id = "back"
text = "Back"
[items.action]
kind = "close"
[[items]]
kind = "toggle"
on = false
[[items]]
kind = "choice"
options = ["One"]
index = 0
[[items]]
kind = "slider"
min = 0.0
max = 1.0
step = 1.0
value = 0.0
[[items]]
kind = "input"
value = ""
[[items]]
kind = "table"
rows = [["No action"]]
[[items]]
kind = "cars"
cars = []
[[items]]
kind = "seek"
value = 0.0
max = 1.0
[[items]]
kind = "icons"
buttons = [{ id = "ok", picture = "logo" }]
[[items]]
kind = "button"
text = "Fixed switch"
[items.action]
kind = "set_switch"
key = "fixed_switch"
value = true
[[items]]
kind = "button"
text = "Fixed number"
[items.action]
kind = "set_number"
key = "fixed_number"
value = 42
[[items]]
kind = "button"
text = "Default sound"
[items.action]
kind = "sound"
name = "coin"
[[items]]
kind = "button"
text = "Default laps"
[items.action]
kind = "race"
car = "s2000_99"
course = "suzuka_east_ps2"
[[items]]
kind = "seek"
value = 0.0
max = 1.0
[items.action]
kind = "set_number"
key = "seek"
"#,
        ),
    ]
}

#[test]
fn script_has_all_items_actions_and_one_shared_main() {
    let pages = all_pages();
    assert!(check(&pages[0]).is_empty(), "{:?}", check(&pages[0]));
    assert!(check(&pages[1]).is_empty(), "{:?}", check(&pages[1]));
    let script = try_to_script(&pages).unwrap();
    assert_eq!(to_script(&pages), script);
    assert_eq!(tiles(&pages), vec!["main", "details"]);
    assert!(script.contains("if (!registered.ok)"), "tile registration failures must be logged");
    for kind in [
        "button", "toggle", "choice", "slider", "input", "label", "heading", "gap", "picture",
        "progress", "table", "cars", "canvas", "seek", "icons",
    ] {
        assert!(script.contains(&format!("kind: \"{kind}\"")), "missing {kind}");
    }
    for call in ["openPage", "closePage", "launchRace", "playSound", "notify", "setInt", "registerMenuTile"] {
        assert!(script.contains(call), "missing {call}");
    }
    assert_eq!(script.matches("export function main()").count(), 1);
    assert!(script.contains("Line one\\nLine \\\"two\\\" \\\\ café 日本 😀"));
    let joined = parts(&pages).unwrap();
    assert_eq!(joined.imports["gtts:events"].iter().collect::<Vec<_>>(), vec!["on"]);
    assert!(!joined.main_body.contains("export function main"));
    assert!(joined.declarations.contains("function show_"));
}

#[test]
fn save_preserves_comments_and_existing_order() {
    let dir = temp_dir();
    let path = dir.join("ordered.toml");
    std::fs::write(
        &path,
        r#"# page comment
help = "Help first"
title = "Before" # title comment
[tile] # tile comment
title = "Tile"
id = "ordered"
# first item
[[items]]
text = "First"
kind = "label"
id = "first"
# second item
[[items]]
kind = "heading"
id = "second"
text = "Second"
"#,
    )
    .unwrap();
    let mut loaded = load(&path).unwrap();
    loaded.page.title = "After".into();
    loaded.page.items[0].text = Some("Changed".into());
    save(&mut loaded).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("# page comment"));
    assert!(text.contains("# title comment"));
    assert!(text.contains("# tile comment"));
    assert!(text.contains("# first item"));
    assert!(text.contains("# second item"));
    assert!(text.find("help =").unwrap() < text.find("title =").unwrap());
    assert!(text.find("id = \"first\"").unwrap() < text.find("id = \"second\"").unwrap());
    assert!(text.contains("title = \"After\""));
    assert!(text.contains("text = \"Changed\""));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn errors_name_the_field_and_state_the_limit() {
    let bad = one_item(
        "slider",
        "id = \"wing\"\nmin = 0.0\nmax = 10.0\nstep = 0.0001\nvalue = 11.0\nunit = \"12345678901234567\"",
    );
    let errors = check(&bad);
    let text = errors.iter().map(ToString::to_string).collect::<Vec<_>>().join("\n");
    assert!(text.contains("items[0].step"), "{text}");
    assert!(text.contains("10000"), "{text}");
    assert!(text.contains("items[0].value"), "{text}");
    assert!(text.contains("items[0].unit"), "{text}");
    assert!(text.contains("16"), "{text}");

    let bad = one_item("input", "id = \"driver\"\nvalue = \"abc\"\nmax_length = 2");
    assert!(check(&bad)[0].to_string().contains("items[0].value"));

    let bad = one_item(
        "icons",
        "buttons = [{ id = \"a\", picture = \"logo\" }, { id = \"b\", picture = \"logo\" }, { id = \"c\", picture = \"logo\" }, { id = \"d\", picture = \"logo\" }, { id = \"e\", picture = \"logo\" }, { id = \"f\", picture = \"logo\" }, { id = \"g\", picture = \"logo\" }, { id = \"h\", picture = \"logo\" }, { id = \"i\", picture = \"logo\" }]",
    );
    assert!(check(&bad).iter().any(|e| e.place().contains("items[0].buttons") && e.message.contains("8")));
}

#[test]
fn layout_uses_the_games_columns_rows_and_content_positions() {
    let page = page(
        "layout",
        r#"title = "Layout"
columns = 2
[tile]
id = "layout"
title = "Layout"
[[items]]
kind = "button"
id = "button"
[[items]]
kind = "toggle"
id = "toggle"
on = false
[[items]]
kind = "choice"
id = "choice"
options = ["A"]
index = 0
[[items]]
kind = "label"
id = "label"
text = "one\ntwo"
[[items]]
kind = "gap"
[[items]]
kind = "table"
id = "table"
text = "Table"
head = ["A"]
rows = [["1"], ["2"]]
[[items]]
kind = "cars"
id = "cars"
cars = ["a", "b", "c", "d", "e", "f"]
[[items]]
kind = "seek"
id = "seek"
value = 0.0
max = 1.0
[[items]]
kind = "icons"
id = "icons"
buttons = [{ id = "a", picture = "logo" }, { id = "b", picture = "logo" }]
"#,
    );
    let rects = layout(&page);
    let button = rects.iter().find(|r| r.item == 0).unwrap();
    assert_eq!((button.x, button.y, button.width, button.height), (20.0, 44.0, 216.0, 24.0));
    let toggle = rects.iter().find(|r| r.item == 1).unwrap();
    assert_eq!((toggle.x, toggle.y, toggle.width, toggle.height), (244.0, 44.0, 216.0, 40.0));
    let choice = rects.iter().find(|r| r.item == 2).unwrap();
    assert_eq!((choice.x, choice.y), (20.0, 86.0));
    let label = rects.iter().find(|r| r.item == 3).unwrap();
    assert_eq!((label.y, label.height), (128.0, 40.0));
    assert!(rects.iter().any(|r| r.part == RectPart::TableRow(1)));
    assert!(rects.iter().any(|r| r.part == RectPart::Car(5)));
    assert_eq!(rects.iter().filter(|r| matches!(r.part, RectPart::SeekSegment(_))).count(), 40);
    assert!(rects.iter().any(|r| r.part == RectPart::Icon(1)));

    let mut long = page.clone();
    long.columns = Some(1);
    long.items = (0..12)
        .map(|i| studio_menus::Item {
            kind: ItemKind::Heading,
            id: Some(format!("h{i}")),
            text: Some(format!("Head {i}")),
            ..studio_menus::Item::new(ItemKind::Heading)
        })
        .collect();
    long.focus = Some("h11".into());
    let visible = layout(&long);
    let last = visible.iter().find(|r| r.item == 11).unwrap();
    assert_eq!(last.y, 330.0);
}

#[test]
fn cross_page_errors_and_tile_limit_are_checked() {
    let mut pages = all_pages();
    pages[0].items[0].action = Some(studio_menus::Action::OpenPage { page: "missing".into() });
    let errors = parts(&pages).unwrap_err();
    assert!(errors.iter().any(|e| e.place().contains("items[0].action.page") && e.message.contains("missing")));

    let mut many = Vec::new();
    for i in 0..9 {
        many.push(page(
            &format!("p{i}"),
            &format!("title = \"P{i}\"\n[tile]\nid = \"p{i}\"\ntitle = \"P{i}\"\n"),
        ));
    }
    assert!(parts(&many).unwrap_err().iter().any(|e| e.message.contains("8")));
}

fn expect_error(page: &studio_menus::Page, place: &str, message: &str) {
    let errors = check(page);
    assert!(
        errors.iter().any(|e| e.place().contains(place) && e.message.contains(message)),
        "missing {place} / {message} in {errors:?}"
    );
}

#[test]
fn library_limits_are_checked_at_their_fields() {
    let mut bad = one_item("button", "");
    bad.title = "x".repeat(65);
    expect_error(&bad, "title", "64");
    let mut bad = one_item("button", "");
    bad.columns = Some(4);
    expect_error(&bad, "columns", "1, 2 or 3");
    bad.focus = Some("missing".into());
    expect_error(&bad, "focus", "missing");
    bad.tile.id = "Upper".into();
    expect_error(&bad, "tile.id", "[a-z0-9]");
    bad.tile.subtitle = Some("x".repeat(41));
    expect_error(&bad, "tile.subtitle", "40");

    let mut bad = one_item("button", "");
    bad.items = (0..301).map(|_| studio_menus::Item::new(ItemKind::Label)).collect();
    expect_error(&bad, "items", "300");
    let mut bad = one_item("choice", "options = [\"A\"]\nindex = 0");
    bad.items[0].options = Some(vec!["A".into(); 101]);
    expect_error(&bad, "options", "100");
    let bad = one_item("input", "value = \"A\"\nmax_length = 65");
    expect_error(&bad, "max_length", "64");
    let bad = one_item("picture", "picture = \"logo\"\nwidth = 441\nheight = 201");
    expect_error(&bad, "width", "440");
    expect_error(&bad, "height", "200");
    let mut bad = one_item("table", "rows = [[\"A\"]]");
    bad.items[0].rows = Some(vec![vec!["A".into()]; 1001]);
    expect_error(&bad, "rows", "1000");
    let mut bad = one_item("cars", "cars = []");
    bad.items[0].cars = Some(vec!["car".into(); 501]);
    expect_error(&bad, "cars", "500");
    let mut bad = one_item("canvas", "width = 440\nheight = 100\ndraw = []");
    bad.items[0].draw = Some(vec![
        studio_menus::Shape::Rect { x: 0.0, y: 0.0, width: 10.0, height: 10.0, colour: "#ffffff".into() };
        65
    ]);
    expect_error(&bad, "draw", "64");
    let bad = one_item("seek", "value = 2.0\nmax = 1.0\nstep = 0.0\nleft = \"12345678901234567\"");
    expect_error(&bad, "step", "above 0");
    expect_error(&bad, "left", "16");

    let bad = one_item(
        "canvas",
        "width = 440\nheight = 100\n[[items.draw]]\nshape = \"text\"\nx = 0.0\ny = 0.0\ntext = \"A\"\nsize = 65\ncolour = \"white\"\n[[items.draw]]\nshape = \"rect\"\nx = 0.0\ny = 0.0\nwidth = 0.0\nheight = 10.0\ncolour = \"#ffffff\"\n[[items.draw]]\nshape = \"picture\"\nx = 0.0\ny = 0.0\nwidth = 10.0\nheight = 10.0\npicture = \"logo\"\nopacity = 1.5",
    );
    expect_error(&bad, "draw[0].size", "6 to 64");
    expect_error(&bad, "draw[0].colour", "#rrggbb");
    expect_error(&bad, "draw[1].width", "1 to 480");
    expect_error(&bad, "draw[2].opacity", "0 to 1");

    let bad = one_item("button", "[items.action]\nkind = \"race\"\ncar = \"car\"\ncourse = \"course\"\nlaps = 100");
    expect_error(&bad, "action.laps", "1 to 99");
    let bad = one_item("button", "[items.action]\nkind = \"sound\"\nname = \"../bad\"\nvolume = 1.5");
    expect_error(&bad, "action.name", "sounds/<name>");
    expect_error(&bad, "action.volume", "0 to 1");
    let mut bad = one_item("button", "[items.action]\nkind = \"message\"\ntext = \"\"");
    expect_error(&bad, "action.text", "empty");
    bad.items[0].action = Some(studio_menus::Action::Message { text: "x".repeat(257) });
    expect_error(&bad, "action.text", "256");
    let mut bad = one_item("toggle", "on = true\n[items.action]\nkind = \"set_switch\"\nkey = \"bad\"");
    bad.items[0].action = Some(studio_menus::Action::SetSwitch { key: "bad\nkey".into(), value: Some(true) });
    expect_error(&bad, "action.key", "control");
    bad.items[0].action = Some(studio_menus::Action::SetSwitch { key: "x".repeat(129), value: Some(true) });
    expect_error(&bad, "action.key", "128");
}

#[test]
fn validation_accepts_what_the_game_accepts() {
    for page in [
        one_item("seek", "value = 2.0\nmax = 1.0"),
        one_item("table", "rows = [[\"A\"]]\nmarked = 1"),
        one_item("table", "rows = [[\"A\"]]\nmarked = 1000"),
        one_item("label", "text = \"Label\"\nhelp = \"Ignored by the game\"\ndisabled = true"),
    ] {
        assert!(check(&page).is_empty(), "{:?}", check(&page));
    }
}

#[test]
fn open_page_cycles_cannot_exceed_the_eight_page_stack() {
    let first = page(
        "first",
        "title = \"First\"\n[tile]\nid = \"first\"\ntitle = \"First\"\n[[items]]\nkind = \"button\"\n[items.action]\nkind = \"open_page\"\npage = \"second\"\n",
    );
    let second = page(
        "second",
        "title = \"Second\"\n[tile]\nid = \"second\"\ntitle = \"Second\"\n[[items]]\nkind = \"button\"\n[items.action]\nkind = \"open_page\"\npage = \"first\"\n",
    );
    let errors = parts(&[first, second]).unwrap_err();
    assert!(errors.iter().any(|e| e.place().contains("action.page") && e.message.contains("8")), "{errors:?}");
}

#[test]
fn explicit_false_fields_and_their_comments_survive_render_and_save() {
    let dir = temp_dir();
    let path = dir.join("defaults.toml");
    let source = r#"title = "Defaults"
[tile]
id = "defaults"
title = "Defaults"
[[items]]
kind = "button"
id = "first"
disabled = false # first disabled note
hidden = false # hidden note
[[items]]
kind = "button"
id = "second"
disabled = true # second disabled note
[[items]]
kind = "icons"
id = "icons"
large = false # large note
buttons = [{ id = "ok", picture = "logo" }]
"#;
    std::fs::write(&path, source).unwrap();
    let mut loaded = load(&path).unwrap();
    loaded.page.items[1].disabled = false;
    let rendered = render(source, &loaded.page);
    for needle in [
        "disabled = false # first disabled note",
        "hidden = false # hidden note",
        "disabled = false # second disabled note",
        "large = false # large note",
    ] {
        assert!(rendered.contains(needle), "missing {needle:?} in {rendered}");
    }
    save(&mut loaded).unwrap();
    let saved = std::fs::read_to_string(&path).unwrap();
    assert!(saved.contains("disabled = false # second disabled note"), "{saved}");
    assert!(saved.contains("large = false # large note"), "{saved}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn inline_items_keep_their_comments_and_inline_form() {
    let source = r#"title = "Inline"
items = [{ kind = "button", id = "b", text = "Before", action = { kind = "message", text = "Hi" } }] # items comment
[tile]
id = "inline"
title = "Inline"
"#;
    let mut page = parse("inline", source).unwrap();
    page.items[0].text = Some("After".into());
    let rendered = render(source, &page);
    assert!(rendered.contains("items = ["), "{rendered}");
    assert!(rendered.contains("# items comment"), "{rendered}");
    assert!(rendered.contains("text = \"After\""), "{rendered}");
    assert!(!rendered.contains("[[items ]]"), "{rendered}");
    assert_eq!(parse("inline", &rendered).unwrap(), page);
}

#[test]
fn save_round_trips_every_item_and_action_field() {
    let dir = temp_dir();
    let path = dir.join("main.toml");
    let original = all_pages().remove(0);
    std::fs::write(&path, toml_edit::ser::to_string_pretty(&original).unwrap()).unwrap();
    let mut loaded = load(&path).unwrap();
    assert_eq!(loaded.page, original);
    loaded.page.items[0].text = Some("Changed".into());
    save(&mut loaded).unwrap();
    let reread = load(&path).unwrap();
    assert_eq!(reread.page.items[0].text.as_deref(), Some("Changed"));
    assert_eq!(reread.page.items.len(), original.items.len());
    assert_eq!(reread.page.items[12].draw, original.items[12].draw);
    assert_eq!(reread.page.items[14].buttons, original.items[14].buttons);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn load_reports_malformed_and_unknown_fields_with_the_path() {
    let dir = temp_dir();
    let path = dir.join("bad.toml");
    std::fs::write(&path, "title = [").unwrap();
    let error = load(&path).unwrap_err().to_string();
    assert!(error.contains("bad.toml"), "{error}");
    std::fs::write(&path, "title = \"Bad\"\nunknown = true\n[tile]\nid = \"bad\"\ntitle = \"Bad\"\n").unwrap();
    let error = load(&path).unwrap_err().to_string();
    assert!(error.contains("bad.toml") && error.contains("unknown"), "{error}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn text_forms_round_trip_and_problems_are_serde() {
    let source = "# keep\ntitle = \"Before\"\n[tile]\nid = \"demo\"\ntitle = \"Demo\"\n[[items]]\nkind = \"input\"\nvalue = \"Ada\"\nmax_length = 12\n";
    let mut page = parse("demo", source).unwrap();
    assert_eq!(page.name, "demo");
    page.title = "After".into();
    let rendered = render(source, &page);
    assert!(rendered.contains("# keep"));
    assert_eq!(parse("demo", &rendered).unwrap().title, "After");
    assert!(permissions(&[page.clone()]).is_empty());
    let json = serde_json::to_string(&page).unwrap();
    assert!(json.contains("\"name\":\"demo\""), "{json}");
    assert!(json.contains("max_length"), "{json}");
    page.title = "x".repeat(65);
    let problems = check(&page);
    let problem = serde_json::to_string(&problems[0]).unwrap();
    assert!(problem.contains("\"code\":\"E_MENU\""), "{problem}");
    assert!(!problem.contains("\"place\""), "{problem}");
}

fn gtmod() -> Option<PathBuf> {
    std::env::var_os("GTMOD_BIN").map(PathBuf::from)
}

#[test]
fn gtmod_build_accepts_every_item_action_and_escaped_text() {
    let Some(gtmod) = gtmod() else {
        eprintln!("GTMOD_BIN not set; external compiler check skipped");
        return;
    };
    let dir = temp_dir();
    let mod_dir = dir.join("mod");
    let output = Command::new(&gtmod)
        .args(["new", mod_dir.to_str().unwrap(), "--id", "studio-menus-test", "--name", "Studio menus test"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stdout));
    std::fs::write(mod_dir.join("scripts/main.ts"), try_to_script(&all_pages()).unwrap()).unwrap();
    let output = Command::new(&gtmod).arg("build").arg(&mod_dir).arg("--json").output().unwrap();
    assert!(
        output.status.success(),
        "gtmod build failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let _ = std::fs::remove_dir_all(dir);
}
