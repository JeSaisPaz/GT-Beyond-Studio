//! The mod's page on the Workshop, through the commands. Runs without the test harness: a picture is read by this same
//! program in its locked-in mode, as the Studio does, and the environment names the stand-in Workshop before any thread.

use std::collections::BTreeSet;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use studio_app::Studio;

/// The models the car tests use.
#[allow(dead_code)]
#[path = "../../studio-car/tests/common/mod.rs"]
mod cars;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(code) = studio_app::start(&args) {
        std::process::exit(code);
    }
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let server = format!("http://{}", listener.local_addr().unwrap());
    let root = std::env::temp_dir().join(format!("studio-publish-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    // A browser that only writes down where it was sent.
    let opened = root.join("opened");
    let browser = root.join("browser.sh");
    fs::write(&browser, format!("#!/bin/sh\nprintf %s \"$1\" > '{}'\n", opened.display())).unwrap();
    #[cfg(unix)]
    fs::set_permissions(&browser, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    // SAFETY: no thread is running yet.
    unsafe {
        std::env::set_var("GT_WORKSHOP_URL", &server);
        std::env::set_var("GT_SITE_URL", "https://site.example");
        std::env::set_var("BROWSER", if cfg!(windows) { Path::new("cmd") } else { &browser });
    }
    let workshop = Arc::new(Mutex::new(Workshop::default()));
    let served = workshop.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            serve(stream, &served);
        }
    });

    let tests: [(&str, &dyn Fn(&Path)); 7] = [
        ("notes_do_not_make_a_mod_wrong", &notes_do_not_make_a_mod_wrong),
        ("a_page_survives_saving_and_undo", &a_page_survives_saving_and_undo),
        ("shots_are_made_to_fit", &shots_are_made_to_fit),
        ("the_page_never_goes_into_the_package", &the_page_never_goes_into_the_package),
        ("update_page_sends_only_changed_shots", &|root| update_page_sends_only_changed_shots(root, &server, &workshop)),
        ("what_became_of_the_versions_and_the_page_is_told", &|root| {
            what_became_of_the_versions_and_the_page_is_told(root, &server, &workshop)
        }),
        ("update_page_sends_the_page_as_it_is_after_signing_in", &|root| {
            update_page_sends_the_page_as_it_is_after_signing_in(root, &server, &workshop)
        }),
    ];
    for (name, test) in tests {
        let started = Instant::now();
        test(&root.join(name));
        println!("test {name} ... ok ({:.1} s)", started.elapsed().as_secs_f32());
    }
    let _ = fs::remove_dir_all(&root);
}

struct Temp {
    dir: PathBuf,
    studio: Studio,
}

impl Temp {
    fn new(dir: &Path) -> Temp {
        let t = Temp { studio: Studio::new(Some(dir.join("home"))), dir: dir.to_path_buf() };
        t.ok("new_project", json!({ "folder": t.mod_dir(), "id": "my-mod", "name": "My mod", "author": "me" }));
        t
    }

    fn mod_dir(&self) -> PathBuf {
        self.dir.join("mod")
    }

    fn ok(&self, name: &str, fields: Value) -> Value {
        self.studio.call(name, fields).unwrap_or_else(|problems| panic!("{name}: {problems:?}"))
    }

    fn code(&self, name: &str, fields: Value) -> String {
        self.studio.call(name, fields).expect_err(name)[0].code.clone()
    }

    fn page(&self) -> Value {
        self.ok("publish_info", json!({}))["page"].clone()
    }

    /// A picture file outside the project, `side` pixels wide and high, in one colour.
    fn picture(&self, name: &str, side: u32, colour: u8) -> PathBuf {
        let path = self.dir.join(name);
        image::RgbImage::from_pixel(side, side, image::Rgb([colour, 40, 90])).save(&path).unwrap();
        path
    }
}

fn notes_do_not_make_a_mod_wrong(dir: &Path) {
    let t = Temp::new(dir);
    t.ok("add_car", json!({ "id": "fox", "name": "Fox", "like": "s2000_99" }));
    // A clear coat on a material that is no paint: the build leaves it off and notes that.
    let mut model = cars::model();
    let coat = json!({ "extensions": { "KHR_materials_clearcoat": { "clearcoatFactor": 1.0 } } });
    model.materials[cars::PLASTIC as usize].extra = Some(coat);
    let source = dir.join("fox.glb");
    fs::write(&source, carmesh::write_glb(&model)).unwrap();
    t.ok("import_model", json!({ "car": "fox", "source": source }));
    t.ok("set_up_car", json!({ "car": "fox" }));
    // Nothing but notes and warnings, one of them that the origin is still to be said.
    let found = t.ok("check", json!({}))["problems"].clone();
    let noted = |found: &Value| found.as_array().unwrap().iter().any(|p| p["severity"] == "good");
    assert!(noted(&found), "{found}");
    assert!(found.as_array().unwrap().iter().any(|p| p["code"] == "W_NO_ORIGIN"), "{found}");
    // A note does not keep the mod from the Workshop.
    t.ok("set_origin", json!({ "from": "Made by me." }));
    let check = t.ok("publish_check", json!({}));
    assert!(noted(&check["missing"]), "{check}");
    assert_eq!(check["ready"], true, "{check}");
}

fn a_page_survives_saving_and_undo(dir: &Path) {
    let t = Temp::new(dir);
    // Nothing taken out of nothing makes no file.
    t.ok("set_page", json!({ "bio": "", "videos": [] }));
    assert!(!t.mod_dir().join("page.toml").exists());

    t.ok("set_page", json!({ "bio": "Line one\r\n\r\nSee https://example.org", "accent": "#C8322A" }));
    fs::write(t.mod_dir().join("page.toml"), format!("# my page\n{}", fs::read_to_string(t.mod_dir().join("page.toml")).unwrap())).unwrap();
    t.ok("set_page", json!({ "videos": ["https://youtu.be/dQw4w9WgXcQ", "https://www.youtube.com/watch?v=aaaaaaaaaaa&t=3"], "repository": "ann/my-mod" }));
    t.ok("add_shot", json!({ "source": t.picture("Car Front.png", 64, 200) }));
    t.ok("add_shot", json!({ "source": t.picture("Car Front.bmp.png", 64, 100) }));
    t.ok("add_shot", json!({ "source": t.picture("car_front.png", 32, 10) }));
    let text = fs::read_to_string(t.mod_dir().join("page.toml")).unwrap();
    assert!(text.starts_with("# my page\n"), "{text}");

    // Another Studio on the same folder reads what was saved.
    let again = Studio::new(Some(dir.join("home2")));
    again.use_project(&t.mod_dir()).unwrap();
    let page = again.call("publish_info", json!({})).unwrap()["page"].clone();
    assert_eq!(page["bio"], "Line one\n\nSee https://example.org");
    assert_eq!(page["accent"], "#c8322a");
    assert_eq!(page["videos"].as_array().unwrap().len(), 2);
    assert_eq!(page["repository"], "ann/my-mod");
    assert_eq!(page["shots"], json!(["page/car_front.png", "page/car_front.bmp.png", "page/car_front_2.png"]));

    // Removing takes the file along, and undo brings both back.
    t.ok("remove_shot", json!({ "index": 0 }));
    assert_eq!(t.page()["shots"], json!(["page/car_front.bmp.png", "page/car_front_2.png"]));
    assert!(!t.mod_dir().join("page/car_front.png").exists());
    t.ok("undo", json!({}));
    assert_eq!(t.page()["shots"].as_array().unwrap().len(), 3);
    assert!(t.mod_dir().join("page/car_front.png").is_file());
    t.ok("redo", json!({}));
    assert!(!t.mod_dir().join("page/car_front.png").exists());

    // What the Workshop would refuse is refused here, and nothing changes.
    let before = fs::read(t.mod_dir().join("page.toml")).unwrap();
    for wrong in [
        json!({ "bio": "x".repeat(4001) }),
        json!({ "bio": "safe\u{202e}txt.exe" }),
        json!({ "accent": "red" }),
        json!({ "videos": ["https://vimeo.com/1"] }),
        json!({ "videos": vec!["dQw4w9WgXcQ"; 5] }),
        json!({ "repository": "https://gitlab.com/ann/my-mod" }),
    ] {
        assert_eq!(t.code("set_page", wrong.clone()), "E_PAGE", "{wrong}");
    }
    assert_eq!(t.code("remove_shot", json!({ "index": 9 })), "E_VALUE");
    assert_eq!(fs::read(t.mod_dir().join("page.toml")).unwrap(), before);
    for n in 0..6 {
        t.ok("add_shot", json!({ "source": t.picture(&format!("more{n}.png"), 8, n) }));
    }
    assert_eq!(t.code("add_shot", json!({ "source": t.picture("ninth.png", 8, 9) })), "E_PAGE");

    // Taking everything out leaves a page with nothing, which clears the one on the Workshop.
    t.ok("set_page", json!({ "bio": "", "accent": "", "videos": [], "repository": "" }));
    assert_eq!(t.page()["accent"], Value::Null);
    assert_eq!(t.page()["bio"], "");
    // A page that cannot be read is not shown as an empty one, and the check says what is wrong with it.
    let text = fs::read_to_string(t.mod_dir().join("page.toml")).unwrap();
    fs::write(t.mod_dir().join("page.toml"), format!("video = []\n{text}")).unwrap();
    assert_eq!(t.page(), Value::Null);
    let check = t.ok("publish_check", json!({}));
    assert!(check["missing"].as_array().unwrap().iter().any(|p| p["file"] == "page.toml"), "{check}");
    fs::write(t.mod_dir().join("page.toml"), text).unwrap();

    // A picture that is gone is said before anything is sent.
    fs::remove_file(t.mod_dir().join("page/more0.png")).unwrap();
    let check = t.ok("publish_check", json!({}));
    assert!(check["missing"].as_array().unwrap().iter().any(|p| p["code"] == "E_PAGE_SHOT"), "{check}");
}

fn shots_are_made_to_fit(dir: &Path) {
    let t = Temp::new(dir);
    // Fine grain, so that the fitted PNG is over 2 MB and has to be drawn smaller.
    let mut seed = 1u32;
    let photo = image::RgbImage::from_fn(4000, 3000, |x, y| {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        let grain = (seed >> 24) as u8 / 2;
        image::Rgb([(x / 32) as u8 + grain, (y / 24) as u8 + grain, grain * 2])
    });
    let source = dir.join("photo.jpg");
    photo.save(&source).unwrap();
    t.ok("add_shot", json!({ "source": source }));
    let png = fs::read(t.mod_dir().join("page/photo.png")).unwrap();
    assert!(png.starts_with(b"\x89PNG") && png.len() <= 2 * 1024 * 1024, "{} bytes", png.len());
    let (width, height) = image::load_from_memory(&png).map(|p| (p.width(), p.height())).unwrap();
    assert!(width <= 1920 && height <= 1080 && width >= 640, "{width} x {height}");
    assert!(width.abs_diff(height * 4 / 3) <= 2, "the shape stays: {width} x {height}");
    // One put there by hand is held to the same: the page does not go out, and the check only warns of it.
    let kept = fs::read(t.mod_dir().join("page/photo.png")).unwrap();
    let wide = dir.join("wide.png");
    image::RgbImage::new(1921, 8).save(&wide).unwrap();
    let mut heavy = kept.clone();
    heavy.resize(2 * 1024 * 1024 + 1, 0);
    for wrong in [fs::read(&wide).unwrap(), heavy, b"GIF89a".to_vec()] {
        fs::write(t.mod_dir().join("page/photo.png"), wrong).unwrap();
        assert_eq!(t.code("update_page", json!({})), "E_BAD_SHOT");
        let check = t.ok("publish_check", json!({}));
        let found = check["missing"].as_array().unwrap().iter().find(|p| p["code"] == "E_BAD_SHOT").expect("said by the check");
        assert_eq!((&found["file"], &found["severity"]), (&json!("page/photo.png"), &json!("warning")));
        assert_eq!(check["ready"], true, "{check}");
    }
    fs::remove_file(t.mod_dir().join("page/photo.png")).unwrap();
    assert_eq!(t.code("update_page", json!({})), "E_PAGE_SHOT");
    let check = t.ok("publish_check", json!({}));
    let found = check["missing"].as_array().unwrap().iter().find(|p| p["code"] == "E_PAGE_SHOT").expect("said by the check");
    assert_eq!(found["severity"], "warning");
    assert_eq!(check["ready"], true, "{check}");
    fs::write(t.mod_dir().join("page/photo.png"), kept).unwrap();
    // A small picture is not made larger.
    t.ok("add_shot", json!({ "source": t.picture("small.png", 100, 5) }));
    let small = image::open(t.mod_dir().join("page/small.png")).unwrap();
    assert_eq!((small.width(), small.height()), (100, 100));
}

fn the_page_never_goes_into_the_package(dir: &Path) {
    let t = Temp::new(dir);
    let built = t.mod_dir().join("build/mod");
    // Without a `page.toml` the folder is the mod's own.
    fs::create_dir_all(t.mod_dir().join("page")).unwrap();
    fs::write(t.mod_dir().join("page/logo.png"), b"picture").unwrap();
    t.ok("build", json!({}));
    assert!(built.join("page/logo.png").is_file());
    // A folder that is named `Page`, as Windows may have it: nothing in it is written over, and none of it is packed.
    fs::rename(t.mod_dir().join("page"), t.mod_dir().join("Page")).unwrap();
    fs::rename(t.mod_dir().join("Page/logo.png"), t.mod_dir().join("Page/one.png")).unwrap();
    t.ok("set_page", json!({ "bio": "Hello" }));
    t.ok("add_shot", json!({ "source": t.picture("one.png", 16, 1) }));
    assert_eq!(t.page()["shots"], json!(["page/one_2.png"]));
    t.ok("build", json!({}));
    assert!(built.join("mod.toml").is_file());
    // The folder of the first build may stay, empty.
    for gone in ["page.toml", "page/logo.png", "page/one_2.png", "Page/one.png"] {
        assert!(!built.join(gone).exists(), "{gone}");
    }

    // `gtmod pack` on the author's own folder, as for a mod made by hand.
    let compiled = t.mod_dir().join("build/adc/scripts");
    fs::create_dir_all(&compiled).unwrap();
    fs::write(compiled.join("main.adc"), b"synthetic").unwrap();
    gtcore::package::pack_dir(&t.mod_dir(), &dir.join("out.gtmod")).unwrap();
    gtcore::package::unpack_file(&dir.join("out.gtmod"), &dir.join("installed")).unwrap();
    assert!(dir.join("installed/mod.toml").is_file());
    assert!(!dir.join("installed/page.toml").exists() && !dir.join("installed/page").exists());
}

/// What the stand-in Workshop was asked and what it holds.
#[derive(Default)]
struct Workshop {
    asked: Vec<String>,
    shots: BTreeSet<String>,
    page: Value,
    /// Whether the account has a GitHub account linked, without which it sends no mod.
    linked: bool,
    /// What `GET /me/mods` lists.
    mine: Vec<Value>,
    /// Why the next page is refused.
    page_refusal: Option<&'static str>,
    /// The status and code with which the next mod is refused.
    mod_refusal: Option<(u16, &'static str)>,
}

fn serve(mut stream: TcpStream, workshop: &Mutex<Workshop>) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut head = Vec::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 {
            return;
        }
        if line == "\r\n" {
            break;
        }
        head.push(line);
    }
    let value = |name: &str| head.iter().find_map(|line| line.to_ascii_lowercase().strip_prefix(name).map(|v| v.trim().to_string()));
    if value("expect:").is_some() {
        stream.write_all(b"HTTP/1.1 100 Continue\r\n\r\n").unwrap();
    }
    let mut body = vec![0; value("content-length:").and_then(|v| v.parse().ok()).unwrap_or(0)];
    reader.read_exact(&mut body).unwrap();
    let mut words = head[0].split_whitespace();
    let (method, path) = (words.next().unwrap(), words.next().unwrap());
    let mut workshop = workshop.lock().unwrap();
    workshop.asked.push(format!("{method} {path}"));
    let shot = path.strip_prefix("/mods/my-mod/page/shots/");
    let (status, answer) = match (method, path, shot) {
        // The sign-in: a server that knows the site's way, and its code.
        ("GET", "/auth/start", _) => (400, json!({})),
        ("POST", "/auth/exchange", _) => (200, json!({ "token": "secret", "user": { "login": "me" }, "expires_at": 0 })),
        _ if value("authorization:").is_none() && path != "/mods/my-mod" => (401, json!({})),
        ("GET", "/me/mods", _) => (200, json!({ "mods": workshop.mine })),
        ("POST", "/mods", _) if !workshop.linked => (403, json!({ "error": { "code": "github_needed", "message": "link GitHub" } })),
        ("POST", "/mods", _) if workshop.mod_refusal.is_some() => {
            let (status, code) = workshop.mod_refusal.unwrap();
            (status, json!({ "error": { "code": code, "message": "no" } }))
        }
        ("POST", "/mods", _) => (201, json!({ "version": "0.1.0", "review_state": "pending" })),
        ("HEAD", _, Some(hash)) => (if workshop.shots.contains(hash) { 200 } else { 404 }, json!({})),
        ("PUT", _, Some(hash)) => {
            // As the server does: a picture is kept under the hash of its bytes, or not at all.
            if gtcore::sha256_hex(&body) == hash {
                workshop.shots.insert(hash.to_string());
                (200, json!({}))
            } else {
                (422, json!({ "error": { "code": "invalid_shot", "message": "not the picture of this address" } }))
            }
        }
        ("PUT", "/mods/my-mod/page", _) => match workshop.page_refusal {
            Some(why) => (422, json!({ "error": { "code": "invalid_bio", "message": why } })),
            None => {
                workshop.page = serde_json::from_slice(&body).unwrap();
                (200, json!({ "state": "pending", "page": {} }))
            }
        },
        _ => (404, json!({ "error": { "code": "mod_not_found", "message": "no such mod" } })),
    };
    let answer = if method == "HEAD" { String::new() } else { answer.to_string() };
    let _ = write!(stream, "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}", answer.len());
}

/// The browser stands open while the author writes on; he then signs in.
fn update_page_sends_the_page_as_it_is_after_signing_in(dir: &Path, server: &str, workshop: &Mutex<Workshop>) {
    // The browser of this test is a script.
    if !cfg!(unix) {
        return;
    }
    let t = Temp::new(dir);
    t.ok("set_page", json!({ "bio": "before" }));
    let opened = dir.parent().unwrap().join("opened");
    let _ = fs::remove_file(&opened);
    std::thread::scope(|scope| {
        let sending = scope.spawn(|| t.ok("update_page", json!({})));
        let until = Instant::now() + Duration::from_secs(20);
        let address = loop {
            let address = fs::read_to_string(&opened).unwrap_or_default();
            if address.contains("code_challenge=") {
                break address;
            }
            assert!(Instant::now() < until && !sending.is_finished(), "no sign-in was asked for");
            std::thread::sleep(Duration::from_millis(20));
        };
        assert!(address.starts_with(&format!("{server}/auth/start?")), "{address}");
        t.ok("set_page", json!({ "bio": "after" }));
        // The site sends the browser back to the Studio's port.
        let of = |name: &str| address.split(['?', '&']).find_map(|pair| pair.strip_prefix(name)).unwrap().to_string();
        let port = of("redirect_uri=http%3A%2F%2F127.0.0.1%3A").split('%').next().unwrap().to_string();
        let mut back = TcpStream::connect(format!("127.0.0.1:{port}")).unwrap();
        write!(back, "GET /cb?code=abc&state={} HTTP/1.1\r\n\r\n", of("state=")).unwrap();
        assert_eq!(sending.join().unwrap()["page"], "pending");
    });
    assert_eq!(workshop.lock().unwrap().page["bio"], "after");
}

fn what_became_of_the_versions_and_the_page_is_told(dir: &Path, server: &str, workshop: &Mutex<Workshop>) {
    let t = Temp::new(dir);
    let session = json!({ "server": server, "session": { "token": "secret", "login": "me", "expires_at": 0 } });
    fs::write(dir.join("home/workshop-session.json"), session.to_string()).unwrap();
    let listed = |id: &str| {
        json!({
            "mod_data": { "id": id, "name": "My mod", "author": "me", "latest_version": "0.1.0" },
            "versions": [{ "version": "0.1.0", "review_state": "approved", "review_reason": null, "pulled": false }],
            "github_error": "repository_moved", "page_state": "rejected", "page_reason": "Too loud.",
        })
    };
    workshop.lock().unwrap().mine = vec![listed("another"), listed("my-mod")];
    let state = t.ok("publish_state", json!({}));
    workshop.lock().unwrap().mine.clear();
    assert_eq!(
        state["versions"],
        json!([{
            "id": "my-mod", "name": "My mod", "version": "0.1.0", "review_state": "approved", "review_reason": null, "pulled": false,
            "github_error": "repository_moved", "page_state": "rejected", "page_reason": "Too loud.",
        }])
    );
}

fn update_page_sends_only_changed_shots(dir: &Path, server: &str, workshop: &Mutex<Workshop>) {
    let t = Temp::new(dir);
    let session = json!({ "server": server, "session": { "token": "secret", "login": "me", "expires_at": 0 } });
    fs::write(dir.join("home/workshop-session.json"), session.to_string()).unwrap();
    assert_eq!(t.code("update_page", json!({})), "E_NO_PAGE");

    t.ok("set_page", json!({ "bio": "Hello", "accent": "#112233" }));
    t.ok("add_shot", json!({ "source": t.picture("one.png", 16, 1) }));
    t.ok("add_shot", json!({ "source": t.picture("two.png", 16, 2) }));
    let puts = || {
        let mut workshop = workshop.lock().unwrap();
        std::mem::take(&mut workshop.asked).into_iter().filter(|line| line.starts_with("PUT")).collect::<Vec<_>>()
    };
    let shots = || -> Vec<String> {
        workshop.lock().unwrap().page["shots"].as_array().unwrap().iter().map(|h| h.as_str().unwrap().to_string()).collect()
    };
    let shot = |hash: &str| format!("PUT /mods/my-mod/page/shots/{hash}");
    let page = "PUT /mods/my-mod/page".to_string();

    assert_eq!(t.ok("update_page", json!({}))["page"], "pending");
    let first = shots();
    assert_eq!(puts(), [shot(&first[0]), shot(&first[1]), page.clone()]);
    assert_eq!(workshop.lock().unwrap().page["bio"], "Hello");
    assert_eq!(workshop.lock().unwrap().page["accent"], "#112233");

    t.ok("remove_shot", json!({ "index": 0 }));
    t.ok("add_shot", json!({ "source": t.picture("three.png", 16, 3) }));
    t.ok("update_page", json!({}));
    let second = shots();
    assert_eq!(second[0], first[1]);
    assert_eq!(puts(), [shot(&second[1]), page.clone()]);

    // Without a linked GitHub account no mod is taken, and the site's account page opens.
    let problems = t.studio.call("publish", json!({})).unwrap_err();
    assert_eq!(problems[0].code, "E_GITHUB_NEEDED", "{problems:?}");
    assert!(problems[0].message.contains("https://site.example/account"));
    if cfg!(unix) {
        let opened = dir.parent().unwrap().join("opened");
        let until = Instant::now() + Duration::from_secs(5);
        while fs::read_to_string(&opened).unwrap_or_default().is_empty() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(fs::read_to_string(&opened).unwrap(), "https://site.example/account");
    }
    assert_eq!(puts(), Vec::<String>::new(), "a refused mod sends no page");

    // With it the mod goes out, and its page after it.
    workshop.lock().unwrap().linked = true;
    let sent = t.ok("publish", json!({}));
    assert_eq!((&sent["review_state"], &sent["page"]), (&json!("pending"), &json!("pending")), "{sent}");
    assert_eq!(puts(), [page.clone()]);

    // What keeps a large mod out has its own words in the window.
    for (status, code, problem) in [(403, "large_needs_approved_mod", "E_LARGE_FIRST"), (507, "server_full", "E_SERVER_FULL"), (422, "upload_damaged", "E_UPLOAD_DAMAGED")] {
        workshop.lock().unwrap().mod_refusal = Some((status, code));
        let problems = t.studio.call("publish", json!({})).unwrap_err();
        assert_eq!(problems[0].code, problem, "{problems:?}");
    }
    workshop.lock().unwrap().mod_refusal = None;
    puts();

    // A page the Workshop refuses leaves the mod sent, and says why.
    workshop.lock().unwrap().page_refusal = Some("no such words");
    let sent = t.ok("publish", json!({}));
    workshop.lock().unwrap().page_refusal = None;
    assert_eq!((&sent["review_state"], &sent["page_problem"]), (&json!("pending"), &json!("no such words")), "{sent}");
    assert_eq!(sent.get("page"), None);
    assert_eq!(puts(), [page]);

    // A picture put in by hand that the Workshop would not take, or one that is gone, keeps the page back, not the mod.
    fs::write(t.mod_dir().join("page/three.png"), b"GIF89a").unwrap();
    for gone in [false, true] {
        if gone {
            fs::remove_file(t.mod_dir().join("page/three.png")).unwrap();
        }
        let sent = t.ok("publish", json!({}));
        assert_eq!((&sent["review_state"], sent.get("page")), (&json!("pending"), None), "{sent}");
        assert!(sent["page_problem"].as_str().unwrap().contains("page/three.png"), "{sent}");
        assert_eq!(puts(), Vec::<String>::new());
    }
}
