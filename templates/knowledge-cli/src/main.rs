//! A command-line recipe store.
//!
//! ```text
//! knowledge-cli propose fix-flaky-test "isolate the test, then bisect the fixtures"
//! knowledge-cli use fix-flaky-test            # prints the strongest recipe
//! knowledge-cli record fix-flaky-test --ok    # or --failed, after following it
//! knowledge-cli list
//! knowledge-cli sweep
//! ```
//!
//! The store lives in a JSON file, `knowledge.json` by default, or the file
//! named by `KNOWLEDGE_FILE`. Every command loads the store, does its work,
//! and saves it again. `sweep` also compacts the file.

use std::{
    ffi::OsStr,
    fs,
    io::Write,
    path::{Path, PathBuf},
};

use servo_mind::{Candidate, Event, Params, Servo, Store};

type Recipes = Store<String>;

fn file() -> PathBuf {
    std::env::var_os("KNOWLEDGE_FILE")
        .map_or_else(|| PathBuf::from("knowledge.json"), PathBuf::from)
}

fn load(path: &Path) -> Recipes {
    if !path.exists() {
        let mut store = Store::new(Params::default()).expect("default parameters are valid");
        store.advance(0);
        return store;
    }
    let text = fs::read_to_string(path)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()));
    let log: Vec<Event<String>> = serde_json::from_str(&text)
        .unwrap_or_else(|error| panic!("{} is not a servo-mind log: {error}", path.display()));
    Store::replay(&log)
        .unwrap_or_else(|error| panic!("{} does not replay: {error}", path.display()))
}

fn save(path: &Path, store: &Recipes) {
    let text = serde_json::to_string_pretty(store.events()).expect("every event serializes");
    // The log is written to a temporary file in the same directory, flushed
    // to the disk, and only then renamed over the old one. The rename is
    // atomic, so a crash leaves the previous log intact rather than half a
    // new one; the crate itself does no file I/O at all.
    let mut name = path
        .file_name()
        .map_or_else(|| OsStr::new("knowledge").to_os_string(), OsStr::to_os_string);
    name.push(".tmp");
    let temporary = path.with_file_name(name);
    {
        let mut file = fs::File::create(&temporary)
            .unwrap_or_else(|error| panic!("cannot create {}: {error}", temporary.display()));
        file.write_all(text.as_bytes())
            .unwrap_or_else(|error| panic!("cannot write {}: {error}", temporary.display()));
        file.sync_all()
            .unwrap_or_else(|error| panic!("cannot flush {}: {error}", temporary.display()));
    }
    fs::rename(&temporary, path)
        .unwrap_or_else(|error| panic!("cannot replace {}: {error}", path.display()));
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        eprintln!("usage: knowledge-cli <propose|use|record|list|sweep> [args]");
        std::process::exit(2);
    }
    let path = file();
    let mut store = load(&path);
    let result = match args[0].as_str() {
        "propose" if args.len() >= 3 => propose(&mut store, &args[1], &args[2]),
        "use" if args.len() >= 2 => r#use(&mut store, &args[1]),
        "record" if args.len() >= 3 => record(&mut store, &args[1], &args[2]),
        "list" => list(&store),
        "sweep" => sweep(&mut store),
        other => {
            eprintln!("unknown command: {other}");
            std::process::exit(2);
        }
    };
    save(&path, &store);
    if let Some(message) = result {
        println!("{message}");
    }
}

fn propose(store: &mut Recipes, job: &str, recipe: &str) -> Option<String> {
    let root = store.root_scope();
    let agent = store.agent("cli");
    let verdict = store
        .admit(Candidate::new(job, root, agent, recipe.to_owned()))
        .expect("valid identifiers");
    if verdict.is_admitted() {
        Some(format!("admitted: {recipe}"))
    } else {
        Some(format!(
            "not admitted: {}",
            verdict
                .rejection()
                .map_or_else(|| "unknown reason".to_owned(), ToString::to_string)
        ))
    }
}

fn r#use(store: &mut Recipes, job: &str) -> Option<String> {
    store
        .best(job, store.root_scope())
        .map(|tile| tile.payload().to_string())
        .or_else(|| Some(format!("nothing known for {job}; propose a recipe")))
}

fn record(store: &mut Recipes, job: &str, outcome: &str) -> Option<String> {
    let success = match outcome {
        "--ok" => true,
        "--failed" => false,
        other => {
            eprintln!("record needs --ok or --failed, not {other}");
            std::process::exit(2);
        }
    };
    let tile = store
        .best(job, store.root_scope())
        .map(servo_mind::Tile::id)?;
    store
        .record_outcome(tile, success)
        .expect("the strongest recipe is active");
    let tile = store.get(tile).expect("tile");
    Some(format!(
        "{job}: {} wins, {} losses",
        tile.wins(),
        tile.losses()
    ))
}

fn list(store: &Recipes) -> Option<String> {
    let mut lines = Vec::new();
    for tile in store.active_in(store.root_scope()) {
        lines.push(format!(
            "{:<24} {:>5.0}%  {}",
            tile.job(),
            tile.strength(store.params().retention, store.now()) * 100.0,
            tile.payload()
        ));
    }
    Some(if lines.is_empty() {
        "nothing yet".to_owned()
    } else {
        lines.join("\n")
    })
}

fn sweep(store: &mut Recipes) -> Option<String> {
    let mut servo = Servo::default();
    let report = servo.cycle(store).expect("valid parameters");
    let replaced = store.compact();
    Some(format!(
        "removed {} tiles; compacted {replaced} events",
        report.swept.len()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recipe_is_proposed_used_recorded_and_swept() {
        let dir = std::env::temp_dir().join(format!("knowledge-cli-test-{}", std::process::id()));
        fs::create_dir_all(&dir).expect("a temporary directory");
        let path = dir.join("knowledge.json");

        let mut store = load(&path);
        assert!(propose(&mut store, "greet", "hello").is_some_and(|m| m.starts_with("admitted")));
        // The first three recipes for a job are admitted without a disproof.
        assert!(propose(&mut store, "greet", "hi").is_some_and(|m| m.starts_with("admitted")));
        propose(&mut store, "greet", "hey");
        assert!(
            propose(&mut store, "greet", "salutations")
                .is_some_and(|m| m.starts_with("not admitted"))
        );
        save(&path, &store);
        let mut store = load(&path);
        assert_eq!(
            r#use(&mut store, "greet").as_deref(),
            Some("hello"),
            "with no evidence, the first recipe by identifier is the strongest"
        );
        for _ in 0..10 {
            record(&mut store, "greet", "--ok");
        }
        save(&path, &store);
        let mut store = load(&path);
        assert_eq!(
            store.best("greet", store.root_scope()).map(|t| t.wins()),
            Some(10)
        );
        assert!(sweep(&mut store).is_some());
        assert_eq!(store.events().len(), 2, "sweep compacts the file");
        save(&path, &store);
        assert_eq!(
            load(&path)
                .best("greet", store.root_scope())
                .map(|t| t.wins()),
            Some(10)
        );

        fs::remove_dir_all(&dir).ok();
    }
}
