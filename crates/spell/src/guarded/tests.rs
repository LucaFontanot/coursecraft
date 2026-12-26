use super::*;

struct Stub;

impl Words for Stub {
    fn check(&self, word: &str) -> bool {
        match word {
            "hang" => loop {
                std::thread::park();
            },
            "break" => std::panic::resume_unwind(Box::new("broken")),
            "slow" => {
                std::thread::sleep(Duration::from_millis(30));
                false
            }
            _ => word == "good",
        }
    }

    fn suggest(&self, _: &str) -> Vec<String> {
        vec!["good".to_owned()]
    }
}

const SHORT: Limits = Limits {
    check: Duration::from_millis(500),
    suggest: Duration::from_millis(500),
    slow: Duration::from_millis(20),
    slow_total: Duration::from_millis(50),
};

#[test]
fn a_dictionary_that_answers_is_kept() {
    let guarded = Guarded::start(Stub, SHORT, 1).expect("thread");
    assert!(guarded.check("good"));
    assert!(!guarded.check("bad"));
    assert_eq!(guarded.suggest("bad"), ["good"]);
    assert!(!guarded.stopped());
    assert!(!was_dropped(1));
}

#[test]
fn a_hang_or_a_panic_drops_the_dictionary_and_words_pass() {
    for (word, files) in [("hang", 2), ("break", 3)] {
        let guarded = Guarded::start(Stub, SHORT, files).expect("thread");
        assert!(guarded.check(word), "{word}");
        assert!(guarded.stopped(), "{word}");
        assert!(guarded.check("bad"), "{word}");
        assert!(guarded.suggest("bad").is_empty(), "{word}");
        assert!(was_dropped(files), "{word}");
    }
}

#[test]
fn many_slow_checks_drop_the_dictionary() {
    let guarded = Guarded::start(Stub, SHORT, 4).expect("thread");
    assert!(!guarded.check("slow"));
    assert!(!guarded.check("slow"));
    assert!(guarded.stopped());
}
