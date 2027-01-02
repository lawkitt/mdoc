//! The rules of names and places (#2170) through their public functions: the
//! fixed cases, and a short run of the random steps
//! (`cargo run --release -p mdoc-pii --example rules_search -- <seed> <count>`
//! plays more).
#[path = "rules/search.rs"]
mod search;
#[path = "rules/world.rs"]
mod world;

use mdoc_pii::rules::{Document, Documents, Find, Names, Numbers, Project, Way};
use mdoc_pii::{Category, Detection, Recognizer};
use std::sync::atomic::{AtomicUsize, Ordering};
use world::World;

const CASES: &str = include_str!("rules/cases.txt");

/// What `play` says of each of the first `count`, in order. Some take far
/// longer than others: of four threads, whoever is done takes the next.
fn each<T: Send>(count: usize, play: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let next = AtomicUsize::new(0);
    let some = || {
        let all = std::iter::repeat_with(|| next.fetch_add(1, Ordering::Relaxed));
        let own = all.take_while(|at| *at < count);
        own.map(|at| (at, play(at))).collect::<Vec<_>>()
    };
    let mut said: Vec<(usize, T)> = std::thread::scope(|scope| {
        let jobs = [(); 4].map(|()| scope.spawn(some));
        (jobs.into_iter())
            .flat_map(|job| job.join().expect("it is played"))
            .collect()
    });
    said.sort_by_key(|(at, _)| *at);
    said.into_iter().map(|(_, one)| one).collect()
}

/// Plays the cases of one world, the first right after its "## ": how many
/// there are, and those that fail.
fn play(cases: &str) -> (usize, Vec<String>) {
    let (mut world, mut title, mut stopped) = (World::default(), "", false);
    let (mut count, mut bad) = (0, Vec::new());
    let lines = cases.lines().enumerate();
    for (at, line) in lines.filter(|(_, line)| !line.is_empty() && !line.starts_with("# ")) {
        if let Some(name) = line.strip_prefix("-- ").or((at == 0).then_some(line)) {
            (title, stopped) = (name, false);
            count += 1;
            continue;
        }
        for step in line.split(" / ") {
            if stopped {
                break;
            }
            if let Err(stop) = world.step(step) {
                stopped = true;
                bad.push(format!("{title}\n    {step}\n    {stop:?}"));
            }
        }
    }
    (count, bad)
}

#[test]
fn every_fixed_case_holds() {
    // Windows checks the file out with "\r\n".
    let cases = CASES.replace("\r\n", "\n");
    let first = cases.find("\n# ").expect("the cases start with a heading");
    let worlds: Vec<&str> = cases[first..].split("\n## ").skip(1).collect();
    let (counts, bad): (Vec<usize>, Vec<Vec<String>>) = each(worlds.len(), |at| play(worlds[at]))
        .into_iter()
        .unzip();
    let (cases, bad) = (counts.iter().sum::<usize>(), bad.concat());
    assert_eq!(cases, 149 + 832);
    assert!(
        bad.is_empty(),
        "{} of {cases} fail:\n{}",
        bad.len(),
        bad.join("\n")
    );
}

#[test]
fn no_random_steps_break_a_rule() {
    // Slow hosted runners need about 80 s for these, and are stopped at 120.
    let played = each(80, |seed| search::search(seed as u64));
    let broken: Vec<String> = played.into_iter().filter_map(Result::err).collect();
    assert!(broken.is_empty(), "{}", broken.join("\n"));
}

/// Sequences in which the search saw a broken rule, though mdoc was right.
#[test]
fn what_is_right_is_no_broken_rule() {
    for steps in [
        // "Ms Lee" is not Mr Ann Lee.
        "A: doc Bob Lee sat. Mr Ann Lee paid. / A: scan Bob Lee|Ann Lee / A: all \
         / A: type Ms Lee came. / A: scan Lee",
        // The user said that she is a firm.
        "A: doc Ann Maria Lee sat. Ann Lee paid. / A: scan Ann Maria Lee / A: all \
         / A: org Ann Maria Lee#0 / A: type Ann Lee Ltd came. / A: scan Ann Lee Ltd=org / A: all",
        "A: doc Elm Row LLP sat. / B@2: doc Elm Row paid. / A: scan Elm Row LLP=org / A: all \
         / B: scan Elm Row=org / B: all / A: move 2",
        // The kept "Lee" was typed over.
        "A: doc Bob met Lee today. / A: scan Lee / A: keep Lee / A: over  Lee|Ann Lee",
        // No scan has read the copy yet.
        "A: doc So x met. / A: over x|Hart / A: scan Hart / A: all / A: over So |So Bo-\\n \
         / A: scan Bo / A: keep Hart / A: double Bo",
        // Each of its words has its answer.
        "A: doc Stone-\\nHart Bob Stone-Hart met. / A: detect Bob / A: not Bob Stone-Hart \
         / A: keep-one Stone-\\nHart#0 / A: scan Hart Bob Stone-Hart",
        // "Ann" is asked about once Peter Roberts has his answer.
        "A: doc - Peter Roberts\\n- Peter\\nRoberts Ann Lee paid. - Peter Roberts\\n- Peter\\n\
         Roberts Ann Lee left. / A: scan Ann Lee / A: keep Ann Lee / A: scan Roberts Ann",
        // One answer is for the firm with and without its legal form.
        "A: doc called Elm Row LLP. left. / A: instead Elm#0 / A: scan called Elm Row \
         / A: keep-one called Elm Row LLP#0",
        // "PERSON_2 Meyer" waits, which is Lucas Meyer.
        "A: doc Lucas paid. Lucas Meyer sat. / C@2: doc Lucas Meyer / C: scan Lucas Meyer / C: all \
         / A: scan Lucas#1 / A: replace Lucas / A: detect § Meyer / A: move 2",
        // The user took "Мирнову Анну" for that number, and corrected another place.
        "A@1: doc <b>Мирнову\\nАнну</b> Мирнова Анна** / A: add Анна Петрова \
         / A: type The landlord Петрова sold it. / A: rename Мирнова Анна#0|Managing director \
         / A: keep-one Мирнову\\nАнну#0 / A: fix Мирнова Анна#0|Анна / A: new Анну#0 \
         / A: list-merge 2|1 / A: double Мирнову#0",
        // "Roberts" is a word of "Peter Roberts", and a case of "Robert".
        "B@2: doc Peter Roberts met Peter Roberts. / A@2: doc Robert Stone ran. \
         / B: scan Peter Roberts / B: all / A: scan Robert Stone / A: all \
         / B: keep-one Peter Roberts#0",
        // So is "Титов" one of "ПЕТРОВ Титов", whose surname it is not.
        "A@2: doc ПЕТРОВ Титов agreed. ПЕТРОВ Титов sat. / A: scan ПЕТРОВ Титов \
         / A: not-one ПЕТРОВ Титов#1 / A: type Tenant Вера Титова met Вера Титова. / A: all",
        // Not a name after the "x" was typed counts, before it does not.
        "A@1: doc Ann Smith ran. / B@1: doc The Smith-Jones paid. / A: scan Ann Smith / A: all \
         / B: scan Smith-Jones / B: all / B: after nes|x / B: not Smith-Jones#0 / B: asks ",
        "A@1: doc Ann Smith ran. / B@1: doc The Smith-Jones paid. / A: scan Ann Smith / A: all \
         / B: scan Smith-Jones / B: not Smith-Jones / B: after nes|x / B: asks Smith-Jonesx",
        // "Mr" at the end of a quoted line.
        "A@2: doc > Mr\\n> Ann Lee Ms Ann Lee came. / B@2: doc Mr Lee rang. / C@2: doc Off. \
         / A: scan Ann Lee / A: all / B: scan Lee / B: all / C: type Lee paid.",
        // A mark that nobody sees glues "Lee" to "and".
        "A@2: doc Lee\u{200e}and Belle. / B@2: doc Partner. / A: move 1 / A: type Ann Lee sat. \
         / A: scan Ann Lee / A: all / B: type Ann Lee met Lee. / B: scan Ann Lee \
         / B: replace-one Ann Lee#0 / B: move 1",
        // "Whitlock" is somebody known, once "Oakes" was marked beside it.
        "A@1: doc Whitlock-\\nOakes a. / B@1: doc Ann Whitlock met Bob. / B: scan Ann Whitlock \
         / B: all / A: scan Whitlock-\\nOakes / A: keep Whitlock-\\nOakes / A: mark Oakes",
        // The "in" of "Barrow-in-Furness" is no word beside a name.
        "A@2: doc We met Barrow-in-Furness Ann Lee today. / A: detect Barrow-in-Furness|Ann \
         / A: not Barrow-in-Furness Ann",
        // "Александру Петрову" is his or hers once both are there.
        "A@2: doc Her son, Daniel, saw Александру Петрову.\\n\\nАлександра Петрова left. \
         / A: scan Петрову#0 / A: rename Петрова#0|The person \
         / A: merge Александру Петрову#0|Петрова#0 / A: type Александр Петров sat. / A: all",
        // "Titov" was accepted as 2 once.
        "A@1: doc Her son, Олега Титова, saw Титов.\\n\\nО. С. Титова left. / A: move 0 \
         / A: detect Олега / A: all / A: give О. С. Титова#0|2 / A: keep-one Титов#0 / A: move 1",
        // After a move each part is asked about, as "Smith-Jones" on one line.
        "A@1: doc We met Ann Smith-\\nJones. / A: scan Ann Smith-\\nJones \
         / A: keep Ann Smith-\\nJones / A: mark Smith / A: move 2",
        // "Elmstead" is left with "Elmstead Ltd", whatever its first letter is.
        "C@0: doc Elmstead Ltd signed. Elmstead LLP too. / C: mark Elmstead Ltd#0 \
         / C: detect Elmstead / C: over E| / C: keep lmstead Ltd#0",
        // Not a name takes "Ann" with it, not the name with a hyphen.
        "A@1: doc Ann Barrow-in-\\nFurness left. / A: detect Barrow-in-\\nFurness / A: scan Ann \
         / A: not Ann Barrow-in-\\nFurness",
        // "Bob" typed right at "Hart" is one word with it.
        "A@1: doc Dear Hartу, **Hartу** agreed. / A: scan Hart#1 / A: keep-one Hart#0 \
         / A: after rt|Bob",
        // "Ann" stood behind another word already when it was answered.
        "A@2: doc Кравцу / B@2: doc Ann Smith-Jones / B: detect Ann / A: after авцу|Ann Lee \
         / B: after es|Ann Lee / A: not-one Ann Lee#0 / A: not Lee#0 / A: type Harrow called.",
        // The "12" is alone in its paragraph before the quote.
        "A@1: doc > Hart's,\\n> 12 Harbour Street,\\n> Leeds\\n> 12 Harbour Street\\n\\n12\\n> Harbour Street, Leeds left. \
         / A: detect 12\\n> Harbour Street, Leeds",
        // The user called "Ann Barrow" there no name, and replaced the "Ann" in it.
        "A@0: doc - Ann Barrow-\\nin-Furness\\n- Lee and Мирнова Анна / A: double nothing \
         / A: mark Ann#0 / A: not-one Ann Barrow#0 / A: double Ann Barrow#0 \
         / A: replace Ann Barrow#2",
        // Not a name at one place, where the line ends after "Barrow-".
        "A@0: doc Paid by Ann Barrow-\\nin-Furness\u{200e}and Belle. Miss Ann Barrow-in-Furness too. _Ann Barrow-in-Furness_\u{200e}and. \
         / A: double nothing / A: detect Ann / A: all / A: not-one Ann Barrow#3",
        // Not a name there; elsewhere the user joined him with "met Ann Barrow-in-Furness".
        "A@2: doc Madame Le Bihan met Ann Barrow-in-\\nFurness. Ann Barrow-in-\\nFurness paid. \
         / A: mark met Ann Barrow-in- \
         / A: same met Ann Barrow-in-\\nFurness#0|Ann Barrow-in-\\nFurness#0 \
         / A: not Ann Barrow-in-\\nFurness#0",
        // The kept name has its answer where the find ends in it, over a line end, too.
        "A@1: doc Ann Barrow-in-Furness met Ann Barrow-in-Furness. Ann Barrow-in-\\nFurness paid. \
         / A: mark Barrow-in-Furness#0 / A: double Ann Barrow-in-Furness#0 \
         / A: new Ann Barrow-in-\\nFurness#0 / A: replace Ann Barrow-in-Furness#3 \
         / A: keep Ann Barrow-in-\\nFurness#0 / A: scan Barrow-in-Furness. Ann Barrow-in-",
        // Kept with its legal form, the firm is kept without it.
        "A@0: doc Contact PERSON_1 today. Sabine\\nMüller called Sabine Müller. Hart left. \
         / A: type The landlord Elmstead Limited paid. Elmstead Ltd called. \
         / A: type The landlord Elmstead Limited paid. Elmstead Ltd called. \
         / A: scan landlord Elmstead Limited / A: keep-one landlord Elmstead Limited#1 \
         / A: keep-one landlord Elmstead Limited#0 / A: scan landlord Elmstead",
        // With its legal form or without, it is one firm.
        "B@1: doc Then Elm Row LLP came. Elm Row\\nLLP wrote to Andre\u{301}. / B: add Elm Row \
         LLP / B: not Elm Row LLP / B: mark Elm Row#1 / B: keep Elm Row#0",
        "A@1: doc Bitte teilen Sie ООО «Кедр» einen Termin mit. Haben Sie Elmstead Limited \
         gesehen? Le 4 juin Общество «Кедр» kam. / A: detect Elmstead / A: replace-one \
         Elmstead#0 / A: mark Elmstead Limited#0 / A: mark Elmstead Limited gesehen / A: not \
         Elmstead#0 / A: not Elmstead Limited gesehen",
        // What no reader takes for a part of the words parts no answer.
        "A@0: doc See Case 1: ann+lee@x.invalid, ann+lee@x.invalid; Lee? / A: add Ann Maria \
         Lee / A: double lee#0 / A: org ann#2 / A: not Lee#1 / A: detect §+lee@x.invalid; Lee \
         / A: not +lee@x.invalid; Lee",
        "A@2: doc Paid by Daniel Hart\u{200e}and ann.lee@x.invalid. Miss ann.lee@x.invalid \
         too. _ann.lee@x.invalid_\u{200e}and. / A: detect Daniel / A: all / A: forget 1 / A: \
         scan PERSON_1\u{200e}and / A: over PER| / A: keep and#0",
        // The "Tenant" that a scan found was asked about as "Tenant Daniel".
        "A@1: doc **Tenant Daniel Andrew Hart** A. Hart pays the ~~old Ann~~ Lucas Meyer rent, \
         ==old Lucas\\nMeyer== Meyer too. / A: instead nothing / A: scan Hart** A. **Tenant / \
         A: not Tenant Daniel",
        // With a full stop typed between, "Mr" is still his title.
        "A@1: doc Then ann.lee@x.invalid came. ann.lee@x.invalid wrote to Ms Lee. / B@1: doc \
         Her son, Иванов, saw Mr Ann Lee.\\n\\nXerox left. / B: double nothing / A: mark Ms \
         Lee#0 / A: all / B: over Ann |.",
        // "Le" alone is nobody.
        "A@0: doc > Bihan,\\n> Le Bihan\\n> 12 Harbour Street\\n\\nLe\\n> Bihan left. / A: \
         double nothing / A: scan Bihan#1 / A: same Bihan#3|Bihan#1 / A: detect Street\\n\\nLe",
        // "Bob Lee" was kept, and then the "Lee" in it.
        "A@2: doc See [it](https://x.invalid/Lee), Müllers. <!-- Müllers --> Bob Lee sat. / A: \
         detect Bob / A: scan Bob Lee sat / A: not Bob Lee sat / A: keep-one Bob Lee#0 / A: \
         all / A: keep-one Lee#1 / A: scan Bob Lee",
        // Somebody is known by the other half of the name.
        "A@1: doc - Barrow-\\nin-Furness\\n- Le Bihan and Bihan / B@1: doc > Signed by DANIEL \
         A HART today.\\n> Кузьма Петров-\\n> Водкин met ANN LEE. / A: type The landlord Анны \
         Петровой paid. Анна Петрова called. / A: scan landlord Анны Петровой / B: not \
         Петров-\\n> Водкин / B: mark Водкин#0",
        // The lines were asked about as one address before.
        "A@0: doc Kind regards\\nMs Lee\\n12 Harbour Street, Leeds\\n\\n12 Harbour Street, \
         Leeds left. / A: detect Ms Lee\\n12 Harbour Street, Leeds / A: detect Ms Lee\\n12 \
         Harbour Street, Leeds=org",
        // A firm's form in the middle of a line makes no firm of it.
        "A@0: doc See Case 1: Ann\\nLee, ООО «Кедр»; A.\\nM. Lee? \
         / A: detect Lee, ООО «Кедр»; A.\\nM. Lee?",
        // "Smith" was kept, and "So Smith" still waits, as on one line.
        "A@2: doc Bob Lee signed. Leeds too. / A: type So Smith met. / A: detect Smith / A: all \
         / A: over  met.|-\\nBo left. / A: detect So § / A: keep Smith#0",
        // "Jones" goes on, which no finder cuts.
        "A@1: doc Bitte teilen Sie Smith-\\nJones einen Termin mit. / A: after s|Ann Lee \
         / A: detect Smith-\\nJones",
        // "van" alone is nobody.
        "A@0: doc > Le Marchant,\\n> Maria van Dyke\\n> 12 Harbour Street\\n\\nLe\\n> Marchant left. \
         / A: detect Maria van Dyke\\n> 12 Harbour Street=org / A: fix Maria van Dyke#0|Dyke \
         / A: detect Le Marchant,\\n> Maria van Dyke=org",
        // "Аннах" was called no name, a form of the "Анна" who stays.
        "A@2: doc - Орлов С В\\n- Смирнова Анна and Смирнова Анна / A: detect В\\n- Смирнова \
         / A: after Анна|x / A: all / A: not Смирнова Аннаx#0",
        // The alias goes over the hyphen, or stands right at the word.
        "A@1: doc So AB-12 met. / A: detect AB-12=case / A: all / A: over  met.|-\\nBo left. \
         / A: scan So AB-12- / A: all",
        "A@2: doc So Smith met. / A: detect Smith / A: all / A: over  met.|-\\nBob left. \
         / A: after mith|Bob / A: detect So §Bob",
        // The user's answer about "Smith" is in the copied sentence, too.
        "A@2: doc So Smith met. Ann paid. / A: detect Smith / A: all / A: over So |So 12345-\\n \
         / A: scan 12345 / A: not Smith#0 / A: double Smith#0 / A: detect Ann",
        // "Иван Петров" was called no name, the plural of "Иван Петр".
        "B@2: doc Иван Петров Hart signed. Иван Петров too. / B: detect Иван / B: over ов|. \
         / B: not Иван Петров#0 / B: all",
        // His name has "Lee" in it now, which his alias says.
        "A@1: doc On Monday **Ann Lee agreed** to pay. Give Ann **Monday morning** off. \
         / A: detect Ann / A: over e|. / A: fix Ann L.e#0|L.e / A: rename Ann#0|Lee \
         / A: after L|Ann Lee / A: same LAnn Lee.e#0|Ann#1",
        // "Daniel A." still has its answer, with a mark in it.
        "A@0: doc See Case 1: A. Hart, Daniel A. Hart; Barrow-in-Furness? / A: mark Hart#0 \
         / A: not A. Hart / A: mark A.#0 / A: not Daniel A. / A: mark A.#1 / A: detect Daniel",
        // One word with a hyphen at the line end has its answer.
        "A@0: doc AB-12 met A M Lee. AB-\\n12 paid. / A: detect AB-\\n12 / A: not AB-\\n12#0 / \
         A: move 1 / A: scan  AB-",
        "A@1: doc On 30 January Александр Петров told Ann Smith-\\nJones. January was cold. \
         Barrow-in-Furness left. / A: detect Ann Smith-\\nJones / A: fix Ann \
         Smith-\\nJones#0|Smith-\\nJones / A: not Smith-\\nJones#0 / A: scan told Ann Smith-",
        // The user kept the "Smith" of "Smith-Bo", and then moved the letter.
        "A@1: doc Ann called. So Smith met. / A: detect Smith / A: all / A: over  met.|-\\nBo left. \
         / A: keep Smith#0 / A: scan Ann / A: move 2",
        // "met" and "A. L" are two finds and one question, without its last stop.
        "C@0: doc Smith-Jones met A.\\nL.. Müller paid. / C: detect A.\\nL / C: scan met \
         / C: keep met A.\\nL.#0",
        // "Madame" and "Dear" come off a name.
        "A@1: doc On Monday **Madame Le Bihan agreed** to pay. / A: detect Madame / A: over an|. \
         / A: mark Le Bih",
        "A@0: doc Dear Daniel Hart, hello. / A: mark Dear Daniel Hart / A: mark Hart#0",
        // And both stay beside an alias.
        "A@1: doc Our Tenant Maya Hart sat. The Tenant Maya Hart paid. / A: scan Hart \
         / A: all / A: detect Maya / A: fix Maya Hart|Maya / A: scan Tenant Maya Hart / A: all",
        // A quote that begins inside the words makes them no name.
        "A@1: doc > ООО\\n> «Кедр»,\\n> ООО «Кедр»\\n> 12 Harbour Street\\n\\nООО «Кедр» left. \
         / A: scan ООО «Кедр»#0 / A: double ООО\\n> «Кедр»#0 / A: not-one ООО\\n> «Кедр»#1 \
         / A: mark ООО «Кедр»#1",
        // Who the user made of two lines is asked about as that one.
        "B@0: doc Bob Lee\\n12 Harbour Street\\n\\nBob Lee\\n12 Harbour Street\\n\\nThe end. \
         / B: detect Bob Lee\\n12 Harbour Street / B: replace-one Bob Lee\\n12 Harbour Street#0 \
         / B: keep Bob Lee\\n12 Harbour Street#1 / B: detect Bob Lee\\n12 Harbour Street=org",
        // "Вераx" is a case of "Вера", and the user kept it.
        "B@0: doc **Вера\\nТитова** Partner. We met [Hart](https://x.invalid) Partner. Вера Титова sat. \
         / B: detect Вера\\nТитова / B: after а|x / B: all \
         / B: keep-one Вераx\\nТитова#0",
        // "A. L." is no name here, whoever else has these initials.
        "A@2: doc Dear Lee, **A.\\nM. Lee** agreed. FORM_2: Maria. \
         / B@2: doc Her son, Bob Lee Ltd, saw A.\\nL..\\n\\nA. L. left. \
         / B: detect A.\\nL / B: double A. L#0 / B: not-one A. L#1 / A: move 1 \
         / B: move 1 / A: type Ann Lee met Bob Lee. / A: scan Ann Lee / A: all / B: all",
        // The user said that both are one.
        "A@0: doc ANN\\nLEE sat. On Monday **Ann agreed** to pay. Give Maria **Monday morning** off. \
         / A: mark Ann#0 / A: over E|. / A: org Ann#0 / A: same ANN\\nL.E#0|Ann#0",
        // The user took the "Mr" of "Mr Stone" into another name.
        "A@1: doc > Титова,\\n> Кравцу\\n> 12 Harbour Street\\n\\nBarrow-in-Furness left. \
         / B@1: doc > Signed by Le\\n> Marchant today.\\n> Belle met Hart. \
         / C@2: doc - Daniel\\n- Daniel Hart and Hart \
         / A: detect Кравцу\\n> 12 Harbour Street=org / A: type Ms Belle Stone came. \
         / A: scan Belle Stone / A: all / B: type Mr Stone rang. / B: all \
         / C: type Mr Stone paid. / C: move 1 / C: detect Daniel\\n- Daniel \
         / C: new Hart Mr#0",
        // "A. M. Lee" stands there on one line, too.
        "A@0: doc A M\\nLee Ann\\nSmith-Jones signed. A. M. Lee too. \
         / A: detect A M\\nLee Ann",
        // "Ann Maria Lee" on the list may be both.
        "A@1: doc <b>Ann Maria\\nLee</b> Partner. **Mr Harts** Partner. **[Ann\\nLee](https://x.invalid)** Partner. \
         / A: detect Maria\\nLee / A: replace Maria\\nLee#0 / A: add Ann Maria Lee",
        // "Mr Ann Lee" right after a quotation mark has both titles then.
        "A@1: doc > Peter Roberts,\\n> Bob\\n> 12 Harbour Street\\n\\nPeter Roberts left. \
         / B@1: doc So wrote Elm Ltd \"Mr Ann Lee has paid us all\" yesterday. Sabine Müller left. \
         / A: type Ms Ann Lee came. / A: scan Ann Lee / A: all / B: type Mr Lee rang.",
        // So has the "Ann Lee" under a "Mr" in a quotation.
        "A@1: doc Ms Ann Lee came. / B@1: doc > Mr\\n> Ann Lee left.\\n\\nThe end. \
         / A: scan Ann Lee / A: all / B: type Mr Lee rang.",
        // The "x" typed after an alias is no half of a name.
        "A@2: doc So Smith met. / A: detect Smith / A: all / A: over So |So 12345-\\n \
         / A: scan 12345 / A: all / A: after 45|x / A: ask Smith#0 / A: scan Smith met",
        // "Петров" is no form of "Анны Петровой", so nothing new is known of him.
        "B@0: doc Александр Петров met Александр Петров. / A@2: doc Анны Петровой left. \
         / B: scan Александр Петров / B: not-one Александр Петров#1 \
         / B: replace-one Александр Петров#0 / B: move 2 / A: scan Анны Петровой / A: all \
         / B: copy",
        // "Mr Daniel" has its answer, and "Hart" is asked about.
        "A@0: doc Mr Daniel Hart paid. / A: scan Daniel Hart \
         / A: fix Daniel Hart|Mr Daniel Hart / A: mark Hart / A: not Mr Daniel \
         / A: scan Daniel Hart paid",
        // A case number before "Ltd" is no firm.
        "A@0: doc AB-12 Ltd & AB-\\n12 LLP signed. Кузьма Петров-Водкин left. \
         / A: detect AB-12=case / A: all",
        // The answer about "Ann Lee" counts where the "Mr" before her is found with her.
        "A@2: doc Lee Bob signed. Maria too. \
         / A: type We met at Mr Ann Lee Hall. Mr Ann Lee paid, then to Mr Ann Lee Hall. \
         / A: scan Mr Ann Lee Hall=other / A: scan Ann Lee / A: not Mr Ann Lee Hall#1 \
         / A: not Mr Ann Lee#0 / A: scan Mr Ann Lee#0",
        // So does one for a firm in which a part was answered since.
        "A@2: doc - Bihan\\n- Bihan and Cмирнову\\nАнну \
         / A: type Tenant Elmstead Ltd met Elmstead Ltd. / A: scan Elmstead Ltd \
         / A: scan Tenant Elmstead Ltd / A: keep-one Tenant Elmstead Ltd#0 \
         / A: not Elmstead Ltd#0 / A: scan Tenant Elmstead",
        // The hyphen that a line end cuts off is no letter of the name.
        "A@2: doc Kind regards\\nLe Bihan\\nBarrow-\\nin-Furness\\n\\nBarrow-in-Furness left. \
         / A: detect Le Bihan\\nBarrow- / A: all / A: give Le Bihan\\nBarrow-#0|1",
        // What nobody asked about before the last step is no loss of its Undo.
        "A@1: doc **Tenant Harts** Barrow-in-Furness pays the ~~old ОРЛОВ\\nС В~~ ОРЛОВ С В rent, ==old Barrow-in-Furness== Ann Barrow-in-\\nFurness too. \
         / A: detect Barrow-in-\\nFurness \
         / A: fix Barrow-in-Furness|Harts** Barrow-in-Furness pays \
         / A: double Ann Barrow-in-\\nFurness#0 / A: scan **Tenant \
         / A: instead Barrow-in-Furness#0",
        // The "т" of "Harт" isn't both words of "Тамара Толстая".
        "A@0: doc Hartу sat. On Monday **Harт agreed** to pay. Give Harт **Monday morning** off. \
         / A: mark Harт#0 / A: after Ha|x / A: add Тамара Толстая / A: not Harт#0 \
         / A: scan **Harт agreed** / A: rename Harт agreed#0|Contact person / A: move 1",
        // "and A. L." and "A. L. and" are the same words.
        "B@0: doc Paid by Тамару\u{200e}and A.\\nL.. Miss Антон Титов too. _A.\\nL._\u{200e}and. \
         / B: detect A.\\nL._\u{200e}and / B: keep and A.\\nL#0",
        // An answer holds where the name comes into the Project's list later.
        "A@2: doc > Cмирнова,\\n> Петров-\\n> Водкин\\n> 12 Harbour Street\\n\\nПетров-\\n> Водкин left. \
         / A: scan Петров#1 / A: over Пет| / A: not Петров#0 \
         / A: rename ров-\\n> Водкин#0|Contact person / A: add Александр Петров",
        // A surname above a full name with it is a name of its own.
        "A@0: doc Kind regards\\nПетров\\nИвана Петрова\\n\\nПетров left. / A: mark Петров#0 \
         / A: not Ивана Петрова / A: detect Петров\\nИвана",
        // "Hart's" has the answer that "Hart" has there.
        "A@1: doc Титов met Hart's. Maya Hart paid. / A: double nothing / A: scan Hart#1 \
         / A: org Hart#0 / A: keep Hart#2 / A: mark Hart's. Maya \
         / A: keep-one Hart's. Maya#0",
    ] {
        assert_eq!(search::play(&split(steps)), Ok(()), "{steps}");
    }
}

/// The checks that let the last of those pass still see a missing question or
/// answer in the same words.
#[test]
fn a_missing_question_is_a_broken_rule() {
    // Of what a scan found over two paragraphs, only the number may go unasked.
    for (letter, words, is_seen) in [
        ("Off.\\n\\n12\\n> Harbour Street, Leeds left.", "12", false),
        (
            "Off.\\n\\n12\\n> Harbour Street, Leeds left.",
            "Harbour",
            true,
        ),
        ("Off.\\n\\n12\\nHarbour Street, Leeds left.", "12", true),
        ("> Off.\\n12\\n> Harbour Street, Leeds left.", "12", true),
        ("Off.\\n\\nLe\\n> Bihan left.", "Le", false),
        ("Off.\\n\\nLe\\n> Bihan left.", "Bihan", true),
        ("Maria van Dyke left.", "van", false),
        ("Maria van Dyke left.", "Dyke", true),
    ] {
        let mut world = World::default();
        world.step(&format!("A@1: doc {letter}")).expect("a letter");
        let said = world.unasked("A", words);
        assert_eq!(said.is_err(), is_seen, "{words:?} of {letter:?}: {said:?}");
    }
    // No finder ends in the middle of a word.
    for (letter, is_seen) in [
        ("Ask Smith-\\nJonesAnn Lee now.", false),
        ("Ask Smith-\\nJones Ann Lee now.", true),
    ] {
        let mut world = World::default();
        world.step(&format!("A@1: doc {letter}")).expect("a letter");
        let said = world.unasked_find("A", "Smith-\nJones");
        assert_eq!(said.is_err(), is_seen, "{letter:?}: {said:?}");
    }
    // Left without a word of the user.
    for steps in [
        "A@1: doc Ann Barrow-\\nin-Furness met Ann Barrow-\\nin-Furness. / A: detect Ann / A: all \
         / A: not-one Ann Barrow#1",
        "A@2: doc He met Ann Barrow-in-\\nFurness. Ann Barrow-in-\\nFurness paid. \
         / A: mark met Ann Barrow-in- \
         / A: same met Ann Barrow-in-\\nFurness#0|Ann Barrow-in-\\nFurness#0 \
         / A: not Ann Barrow-in-\\nFurness#0",
        "A@1: doc So Иван Петров and Иван Петр. / A: scan Иван Петров|Иван Петр / A: all \
         / A: not-one Иван Петров#0",
        "A@1: doc So Смирнова Аннах and Смирнова Анна. / A: scan Смирнова Аннах|Смирнова Анна \
         / A: all / A: not-one Смирнова Аннах#0",
    ] {
        let said = search::unsaid(&split(steps));
        let is_seen = (said.as_ref()).is_err_and(|why| why.contains(", left in A: "));
        assert!(is_seen, "{steps}: {said:?}");
    }
    // Found, and nobody asks.
    for steps in [
        // More words than the name were kept.
        "A@1: doc Ask Bob. Ann Barrow-in-\\nFurness office shut. \
         / A: mark Ann Barrow-in-\\nFurness office / A: keep Ann Barrow-in-\\nFurness office \
         / A: scan Bob. Ann Barrow-in-",
        // "landlord Elmstead" is not said of "Elmstead", nor a firm of a person.
        "A@1: doc The landlord Elmstead Limited paid. / A: scan landlord Elmstead Limited \
         / A: keep landlord Elmstead Limited / A: scan Elmstead",
        "A@1: doc The landlord Ann Lee Ltd paid. / A: scan landlord Ann Lee Ltd \
         / A: keep landlord Ann Lee Ltd / A: scan landlord Ann Lee",
        // Only a part of the name was kept, or more than one word at a line end.
        "A@1: doc Then Bob Lee sat. / A: scan Bob Lee sat / A: not Bob Lee sat \
         / A: mark Lee / A: keep Lee / A: scan Bob Lee",
        "A@1: doc Bob told Ann Barrow-\\nHart. / A: scan Ann Barrow-\\nHart \
         / A: not Ann Barrow-\\nHart / A: scan Bob told Ann Barrow-",
        // "Tenant Daniel" says nothing of Daniel, with a mark in it or not.
        "A@1: doc See Tenant Daniel Hart now. / A: mark Tenant Daniel / A: not Tenant Daniel \
         / A: mark Tenant / A: detect Daniel",
        // The other name has no answer, nor has the one in longer words.
        "A@1: doc Elm Row LLP met Ann Lee. / A: scan Elm Row LLP|Ann Lee / A: keep Elm Row LLP",
        "A@1: doc See Elmstead Limited gesehen. / A: scan Elmstead Limited \
         / A: mark Elmstead Limited gesehen / A: not Elmstead Limited gesehen",
        "A@1: doc Paid by Tenant Daniel. / A: scan Daniel / A: mark Tenant Daniel \
         / A: not Tenant Daniel",
        // Only longer words have an answer, not the name with its title in them.
        "A@2: doc We met at Mr Ann Lee Hall. / A: scan Mr Ann Lee Hall=other \
         / A: not Mr Ann Lee Hall / A: scan Mr Ann Lee",
        // Nor has another firm than the one that was kept.
        "A@2: doc Tenant Elm Hart Ltd paid. / A: scan Tenant Elm Hart Ltd \
         / A: keep Tenant Elm Hart Ltd / A: mark Hart Ltd / A: not Hart Ltd \
         / A: scan Tenant Elm",
        // Other words than "and A. L.", and a "Hart's" that has no answer.
        "B@0: doc Paid by and A.\\nL.. _A.\\nK._\u{200e}and. / B: detect A.\\nK._\u{200e}and|and A.\\nL \
         / B: keep and A.\\nL#0",
        "A@1: doc He met Hart's. Maya Hart paid. He met Hart's. / A: scan Hart's#1 \
         / A: mark Hart's. Maya / A: keep-one Hart's. Maya#0",
    ] {
        let said = search::unasked(&split(steps));
        let is_it = |why: &String| {
            ["nobody asks about", "not asked", "is left with"]
                .iter()
                .any(|w| why.contains(w))
        };
        let is_seen = said.as_ref().is_err_and(is_it);
        assert!(is_seen, "{steps}: {said:?}");
    }
    // Nobody asks about the other after a Replace.
    let said = search::unasked(&split(
        "A@1: doc Ann Lee met Bob Hart. / A: detect Ann Lee|Bob Hart / A: replace Ann Lee",
    ));
    let is_seen = (said.as_ref()).is_err_and(|said| said.contains("is gone after a Replace"));
    assert!(is_seen, "{said:?}");
    // An Undo that loses what waited before the last step.
    let said = search::lost(&split(
        "A@1: doc Ann Lee sat. Bob left. / A: scan Ann Lee / A: double Bob / A: undo",
    ));
    assert_eq!(said.as_deref(), Some("Ann Lee"));
    // A name that is lost after its title, and a title that was asked about alone.
    for (steps, word) in [
        (
            "A@1: doc On Monday **Madame Le Bihan agreed** to pay. / A: detect Madame \
             / A: over an|. / A: mark Le Bih",
            "Le",
        ),
        (
            "A@0: doc Dear Daniel Hart, hello. / A: mark Dear Daniel Hart / A: mark Hart#0",
            "Daniel",
        ),
        (
            "A@1: doc The Tenant paid Hart. / A: mark Tenant / A: mark Hart",
            "Tenant",
        ),
    ] {
        let said = search::bared(&split(steps));
        let why = format!("{word:?} of ");
        let is_seen = (said.as_ref()).is_err_and(|said| said.starts_with(&why));
        assert!(is_seen, "{steps}: {said:?}");
    }
    // A name after its role, and a role alone: each is known from the other letter.
    for (steps, word) in [
        (
            "A@1: doc The Tenant Maya Hart sat. / B@1: doc The Tenant Hart came. \
             / A: mark Tenant Maya Hart / A: all / B: mark Tenant / B: not Tenant / B: not Hart",
            "Hart",
        ),
        (
            "A@1: doc The Tenant Maya Hart sat. / B@1: doc The Tenant came. \
             / A: mark Tenant Maya Hart / A: all / B: not Tenant",
            "Tenant",
        ),
    ] {
        let said = search::unsaid(&split(steps));
        let why = format!("{word:?}, known in A, left in B");
        let is_seen = (said.as_ref()).is_err_and(|said| said.starts_with(&why));
        assert!(is_seen, "{steps}: {said:?}");
    }
    // Marked at one place, and still no name at the other, in a quote or not.
    for steps in [
        "A@1: doc The Ann Lee left. Our Ann Lee paid. / A: scan Ann Lee \
         / A: not-one Ann Lee#1 / A: mark Ann Lee#0",
        "A@1: doc > Ann\\n> Lee left.\\n\\nAnn Lee paid. / A: scan Ann Lee \
         / A: not-one Ann\\n> Lee#0 / A: mark Ann Lee#0",
    ] {
        let said = search::unmarked(&split(steps));
        let is_seen = (said.as_ref()).is_err_and(|why| why.contains("is still no name"));
        assert!(is_seen, "{steps}: {said:?}");
    }
    // A person's alias, or another firm's, before a legal form.
    for (steps, why) in [
        (
            "A@1: doc Ann Lee sat. / B@1: doc Lee Ltd paid. / A: scan Ann Lee / A: all \
             / B: mark Lee / B: all",
            "is a person",
        ),
        (
            "A@1: doc Elm Row Ltd sat. / B@1: doc Elm Row LLP paid. / A: mark Elm Row=org \
             / A: all / B: mark Elm Row=org / B: all",
            "are of one firm",
        ),
        // Also beside a case number that stands so.
        (
            "A@1: doc Elm Row Ltd sat. / B@1: doc Elm Row LLP, AB-12 Ltd & AB-12 LLP paid. \
             / A: mark Elm Row=org / A: all / B: detect AB-12=case / B: mark Elm Row=org / B: all",
            "\"Elm Row\" are of one firm",
        ),
        // One end of a known name, and what starts with another firm's form.
        (
            "A@1: doc Ann Lee sat. / B@1: doc Ann Lee & Bob Hart Ltd signed. / A: scan Ann Lee \
             / A: all / B: mark Lee & Bob Hart Ltd=org / B: all",
            "takes half of \"Ann Lee\"",
        ),
        (
            "A@1: doc Elm Row Ltd & Bob Hart LLP signed. / A: mark Ltd & Bob Hart LLP=org \
             / A: all",
            "takes another firm's form",
        ),
        (
            "A@1: doc Elm Row Ltd \"Ann Lee has paid\" today. \
             / A: mark Ltd \"Ann Lee has paid\"=org / A: all",
            "takes another firm's form",
        ),
    ] {
        let said = search::joined(&split(steps));
        let is_seen = (said.as_ref()).is_err_and(|said| said.contains(why));
        assert!(is_seen, "{steps}: {said:?}");
    }
    // A mark that begins with a form says nothing of the other places, and
    // "Same as…" nothing of another Project.
    for (steps, why) in [
        (
            "A@1: doc Ann Lee sat. / B@1: doc Lee Ltd paid. Elm Row Ltd & Bob Hart left. \
             / A: scan Ann Lee / A: all / B: mark Ltd & Bob Hart=org / B: mark Lee / B: all",
            "is a person",
        ),
        (
            "A@1: doc Ann Lee sat. / B@1: doc Hart Ltd paid. Lee Ltd left. / A: scan Ann Lee \
             / A: all / B: mark Lee / B: all / B: scan Ltd=org",
            "is a person",
        ),
        (
            "A@1: doc Hart Ltd met Elm Row Ltd and Elm Row LLP. \
             / A: detect Elm Row Ltd=org|Elm Row LLP=org / A: all / A: scan Ltd=org \
             / A: give Elm Row LLP#0|1",
            "are of one firm",
        ),
        (
            "A@1: doc Ann Lee Ltd met Bob Hart. / A: detect Ann Lee Ltd=org|Bob Hart / A: all \
             / A: same Ann Lee Ltd#0|Bob Hart#0 / C@2: doc Ann Lee sat. / D@2: doc Lee Ltd paid. \
             / C: scan Ann Lee / C: all / D: mark Lee / D: all",
            "is a person",
        ),
    ] {
        let said = search::joined_beside(&split(steps));
        let is_seen = (said.as_ref()).is_err_and(|said| said.contains(why));
        assert!(is_seen, "{steps}: {said:?}");
    }
    // A Fix gives a firm's name to the firm with its form, not to a longer one.
    let steps = split(
        "A@1: doc ООО «Северный мост» met Daniel. ООО «Северный мост» left. So ООО «Северный \
         мост Юг» came. / A: detect ООО «Северный мост»=org|ООО «Северный мост Юг»=org / A: all \
         / A: fix ООО «Северный мост»#1|мост» / A: fix мост|«Северный мост»",
    );
    for (number, is_seen) in [(3, false), (2, true)] {
        let said = search::fixed_as(&steps, number);
        let is_it = said.as_ref().is_err_and(|said| said.contains("Fix took"));
        assert_eq!(is_it, is_seen, "{number}: {said:?}");
    }
    // Only the person in a firm's name may still be found under an alias.
    for (steps, words, category, is_seen) in [
        (
            "A: doc Ann Lee Ltd sat. / A: scan Ann Lee Ltd=org / A: all",
            "Ann Lee",
            Category::Person,
            false,
        ),
        (
            "A: doc Ann Lee Ltd sat. / A: scan Ann Lee Ltd=org / A: all",
            "Ann Lee",
            Category::Organization,
            true,
        ),
        (
            "A: doc Ann Lee Ltd sat. / A: scan Ann Lee Ltd=org / A: all",
            "Ann Lee Ltd",
            Category::Person,
            true,
        ),
        (
            "A: doc Ann Lee sat. / A: scan Ann Lee / A: all",
            "Ann",
            Category::Person,
            true,
        ),
    ] {
        let said = search::still_found(&split(steps), words, category);
        let is_it = said
            .as_ref()
            .is_err_and(|said| said.contains("was decided"));
        assert_eq!(is_it, is_seen, "{steps}, {words}: {said:?}");
    }
    // Nor may anybody else be called what one was given.
    let steps = "A@1: doc Elm Row Ltd \"Ann Lee has paid Bob Hart. / A: scan Bob Hart \
                 / A: scan Ltd \"Ann Lee has / A: all";
    let given = search::with_form_of(&split(steps), "Ltd \"Ann Lee has");
    assert_eq!(given.len(), 1, "{given:?}");
    // A form alone in the next line, as the model read it, and as the user listed it.
    for (recognizer, is_below) in [(Recognizer::Model, true), (Recognizer::UserList, false)] {
        let one = Detection {
            range: 0..7,
            category: Category::Person,
            score: 1.0,
            recognizer,
        };
        assert_eq!(
            world::form_below(&one, "Row\nLLP"),
            is_below,
            "{recognizer:?}"
        );
    }
    // Only one half of a name over a line end, where the user marked none.
    for steps in [
        "A@1: doc He met Petrov-\\nVodkin today. / A: detect Petrov-\\nVodkin",
        "A@1: doc Ann Vodkin paid. / B@1: doc He met Petrov-\\nVodkin today. \
         / A: scan Ann Vodkin / A: all / B: detect Petrov-\\nVodkin",
        // Also with an alias before it in the letter.
        "A@1: doc So Smith met Petrov-\\nVodkin. / A: scan Smith / A: all \
         / A: detect Petrov-\\nVodkin",
        // Nor does an answer to the same word at another place part it.
        "A@1: doc Vodkin paid. He met Petrov-\\nVodkin today. / A: scan Vodkin \
         / A: keep-one Vodkin#0 / A: detect Petrov-\\nVodkin",
        // Nor one to the whole name before a move.
        "A@1: doc He met Petrov-\\nVodkin today. / A: detect Petrov-\\nVodkin \
         / A: keep Petrov-\\nVodkin / A: move 2",
    ] {
        let said = search::halved(&split(steps));
        let is_seen = (said.as_ref()).is_err_and(|why| why.contains("is parted"));
        assert!(is_seen, "{steps}: {said:?}");
    }
    // Two lines that are each somebody's, with a mark in them or not.
    for (text, count) in [
        ("Ann Lee;\nMary Lee", Some(2)),
        ("Lee, Ann\nM. Lee?", Some(2)),
        ("ООО «Кедр»;\nM. Lee?", Some(2)),
        ("Lee, ООО «Кедр»; A.\nM. Lee?", None),
    ] {
        let lines = world::line_by_line(text, &(0..text.len()));
        assert_eq!(lines.map(|lines| lines.len()), count, "{text:?}");
    }
    // One address for two lines, where another one waited.
    for (wait, is_it) in [
        ("Ms Lee\n12 Harbour Street", true),
        ("Lee\n12 Harbour Street", true),
        ("Ann Lee\n12 Harbour Street", false),
        ("Ms Lee", false),
    ] {
        let said = world::waited(wait, "Lee\n12 Harbour Street");
        assert_eq!(said, is_it, "{wait:?}");
    }
    // "Mr Ann Lee" takes the "Lee" that may be the other letter's Ms Lee.
    for (lee, is_seen) in [("Lee", true), ("Mr .Lee", false), ("Mr Lee", false)] {
        let steps = format!(
            "A@1: doc Ms Lee paid. / B@1: doc Mr Ann Lee came. {lee} left. / A: scan Lee / A: all \
             / B: scan Ann Lee|Lee#1"
        );
        let said = search::alone(&split(&steps));
        let is_it = |why: &String| why.contains("but is new");
        assert_eq!(said.as_ref().is_err_and(is_it), is_seen, "{lee}: {said:?}");
    }
    // Somebody with the other title, or one of two, as the real words say it.
    let stones = |last: &str| {
        format!(
            "A@1: doc Ms Belle Stone came. / B@1: doc Mr Stone rang. / C@1: doc {last} \
             / A: scan Belle Stone / A: all / B: scan Stone / B: all / C: scan Stone"
        )
    };
    for (steps, words, number, why) in [
        (
            "A@1: doc Ms Ann Lee came. / B@1: doc He wrote \"Mr Ann Hart has paid\" to Mr Lee. \
             / A: scan Ann Lee / A: all / B: scan Lee"
                .to_owned(),
            "Lee",
            1,
            "has the other title than 1",
        ),
        (
            "A@1: doc Ms Ann Lee came. / B@1: doc > Mr\\n> Ann Hart left.\\n\\nMr Lee rang. \
             / A: scan Ann Lee / A: all / B: scan Lee"
                .to_owned(),
            "Lee",
            1,
            "has the other title than 1",
        ),
        (
            stones("Hart met Stone."),
            "Stone",
            2,
            "may be somebody else than 2",
        ),
        (
            stones("Hart Ms Stone paid.") + " / C: scan Hart Ms / C: replace Hart Ms#0",
            "Stone",
            2,
            "with the other title",
        ),
    ] {
        let said = search::taken(&split(&steps), words, number);
        let is_seen = (said.as_ref()).is_err_and(|said| said.contains(why));
        assert!(is_seen, "{steps}: {said:?}");
    }
    // Two names of one person that no list holds together.
    let said = search::unlisted(&split(
        "A@1: doc <b>Ann Maria\\nLee</b> Partner. **Mr Harts** Partner. \
         **[Ann\\nLee](https://x.invalid)** Partner. / A: detect Maria\\nLee \
         / A: replace Maria\\nLee#0 / A: add Ann Maria Lee",
    ));
    let is_seen = (said.as_ref()).is_err_and(|said| said.contains("is asked about as"));
    assert!(is_seen, "{said:?}");
    // An answer with a name that the user never gave him.
    let said = search::unsame(&split(
        "A@0: doc ANN\\nLEE sat. Ann agreed. / A: mark Ann#0 / A: over E|. / A: org Ann#0 \
         / A: same ANN\\nL.E#0|Ann#0",
    ));
    let is_seen = (said.as_ref()).is_err_and(|said| said.contains("an answer says \"Ann\""));
    assert!(is_seen, "{said:?}");
    // The half of a name typed after an alias, and a "Daniel" with no answer
    // about the "Hart" after him.
    let said = search::halved(&split(
        "A@2: doc So 12345 met. / A: scan 12345 / A: all \
         / A: after 45|Bob-\\nSmith / A: detect Bob-\\nSmith",
    ));
    let is_seen = (said.as_ref()).is_err_and(|said| said.contains("is parted"));
    assert!(is_seen, "{said:?}");
    let said = search::unasked(&split(
        "A@0: doc Mr Daniel Hart paid. / A: mark Mr Daniel / A: not Mr Daniel \
         / A: scan Daniel Hart paid",
    ));
    let is_seen = (said.as_ref()).is_err_and(|said| said.contains("is not asked about"));
    assert!(is_seen, "{said:?}");
    // What may stay where the user kept it: a case of that very name, initials
    // that are somebody else's, and "Петров" beside a name that is only hers.
    for (steps, words, number, is_his) in [
        (
            "B@0: doc Верах Титова sat. Вера Титова left. / B: scan Верах Титова|Вера Титова \
             / B: all / B: keep-one Верах Титова#0",
            "Титова",
            2,
            true,
        ),
        (
            "B@0: doc Анна Титова sat. Вера Титова left. / B: scan Анна Титова|Вера Титова \
             / B: all / B: keep-one Анна Титова#0",
            "Титова",
            2,
            false,
        ),
        (
            "A@1: doc Ann Lee sat. / B@2: doc So A. L. left. / A: scan Ann Lee / A: all \
             / B: scan A. L / B: not A. L / B: move 1",
            "A. L",
            1,
            true,
        ),
        (
            "A@1: doc A. L. sat. / B@2: doc So A. L. left. / A: scan A. L / A: all \
             / B: scan A. L / B: not A. L / B: move 1",
            "A. L",
            1,
            false,
        ),
        (
            "A@2: doc Анны Петровой left. / B@0: doc Александр Петров met Александр Петров. \
             / A: scan Анны Петровой / A: all / B: scan Александр Петров \
             / B: not-one Александр Петров#1 / B: replace-one Александр Петров#0 / B: move 2",
            "Петров",
            2,
            true,
        ),
        (
            "A@2: doc Анна Петрова left. / B@0: doc Александр Петров met Александр Петров. \
             / A: scan Анна Петрова / A: all / B: scan Александр Петров \
             / B: not-one Александр Петров#1 / B: replace-one Александр Петров#0 / B: move 2",
            "Петров",
            2,
            false,
        ),
        // An answer of another Project, where a letter here has him, and one
        // about the other "Петров".
        (
            "B@1: doc Harт agreed Stone paid. / A@0: doc On Monday **Harт agreed** to pay. \
             Give Harт leave. / B: mark Harт agreed Stone / B: all / A: mark Harт#0 \
             / A: not Harт#0 / A: scan **Harт agreed** / A: rename Harт agreed#0|Contact person \
             / A: move 1",
            "Harт",
            1,
            false,
        ),
        (
            "A@2: doc Петров-\\n> Водкин left. Петров-\\n> Водкин paid. / A: scan Петров#0 \
             / A: not-one Петров#1 / A: add Александр Петров",
            "Петров",
            1,
            false,
        ),
    ] {
        let stays = search::may_stay(&split(steps), words, number);
        assert_eq!(stays, is_his, "{steps}");
    }
    // What was put under a name by hand, and whether it says more of that name.
    for (full, words, is_more) in [
        ("Le Bihan\nBarrow-", "Barrow", true),
        ("Le Bihan\nBarrow-", "Hart", false),
        ("Le Bihan\nBarrow-", "Barrows", false),
        ("Тамара Толстая", "Harт", false),
    ] {
        assert_eq!(
            search::says_more(full, words),
            is_more,
            "{words:?} of {full:?}"
        );
    }
    // A surname above a full name with it, and above another's.
    for (words, after, is_two) in [
        ("Петров\nИвана", " Петрова\n\nПетров left.", true),
        ("Петров\nИвана", " Титова left.", false),
        ("Петров\nИвана", " left.", false),
        ("Петров Ивана", " Петрова left.", false),
    ] {
        assert_eq!(
            world::surname_again(words, after),
            is_two,
            "{words:?}{after}"
        );
    }
    // Initials and the surname below them, where the text has them on one line.
    for (words, text, is_it) in [
        ("A M\nLee", "A M\nLee Ann sat. A. M. Lee too.", true),
        ("A M\nLee", "A M\nLee Ann sat. Ann Lee too.", false),
        ("Ann\nLee", "Ann\nLee Hart sat. Ann Lee too.", false),
    ] {
        assert_eq!(
            world::initials_again(words, text),
            is_it,
            "{words:?} of {text:?}"
        );
    }
}

fn split(steps: &str) -> Vec<String> {
    steps.split(" / ").map(str::to_owned).collect()
}

/// Two that were one while a full stop parted them from the next line, and whom
/// a lone name over a line end alone would make one.
#[test]
fn one_number_over_a_line_end_is_a_broken_rule() {
    let steps = |a: &str, b: &str| {
        split(&format!(
            "A@1: doc We met Ann.\\n{a} today. / B@1: doc We met Ann.\\n{b} today. \
             / A: detect Ann / A: all / B: detect Ann / B: all \
             / A: over .\\n|\\n / B: over .\\n|\\n"
        ))
    };
    let said = search::joined_lines(&steps("Lee", "Hart"));
    assert!(said.is_err_and(|why| why.contains("over a line end")));
    // Before the same word they may be one.
    assert_eq!(search::joined_lines(&steps("Lee", "Lee")), Ok(()));
    // And a third letter may say who they are.
    let mut more = steps("Lee", "Hart");
    more.splice(0..0, split("C@1: doc Ann paid. / C: detect Ann / C: all"));
    assert_eq!(search::joined_lines(&more), Ok(()));
}

/// Offsets are of the text that the caller has, also where an alias in it is
/// not brought up to date yet; and a chain of hyphens is no endless name.
#[test]
fn a_text_with_an_old_alias_is_read_as_it_is() {
    let (mut names, mut numbers) = (Names::default(), Numbers::default());
    let mut project = Project {
        names: &mut names,
        numbers: &mut numbers,
        id: Some("1"),
        documents: Documents::of(&[]),
        copies: &[],
        apart: &[],
    };
    let chain = ["Ивана"; 40].join("-");
    let mut d = Document::new("a", format!("Ann Lee met Bob. {chain}"));
    let find = |start: usize, end: usize| Find::new(start.into()..end.into(), Category::Person);
    project.scanned(&mut d, &[find(0, 7)]);
    let asked = project.proposals(&d);
    project.accept(&mut d, &asked).expect("Ann Lee");
    project.rename(1, "Managing director").expect("a label");
    project.point(&mut d, 13.into()..16.into(), Category::Person);
    let asked = project.proposals(&d);
    project.accept(&mut d, &asked).expect("Bob");
    let (text, _) = project
        .let_out(&mut d, Way::CopyForAi, None)
        .expect("all decided");
    assert_eq!(text, format!("MANAGING_DIRECTOR_1 met PERSON_2. {chain}"));
}

/// A paragraph moved, and one duplicated: whoever stood there stands there.
#[test]
fn a_moved_paragraph_keeps_its_names() {
    let (mut names, mut numbers) = (Names::default(), Numbers::default());
    let mut project = Project {
        names: &mut names,
        numbers: &mut numbers,
        id: Some("1"),
        documents: Documents::of(&[]),
        copies: &[],
        apart: &[],
    };
    let mut d = Document::new("a", "Ann Lee paid.\n\nThe end.");
    project.scanned(&mut d, &[Find::new(0.into()..7.into(), Category::Person)]);
    let asked = project.proposals(&d);
    project.accept(&mut d, &asked).expect("Ann Lee");
    // Down past "The end.", then a second time below itself.
    let down = [(0..16, ""), (24..24, "\n\nPERSON_1 paid.")];
    project
        .edit_all(&mut d, &down, &[(0..14, 10)])
        .expect("moved");
    let again = [(24..24, "\n\nPERSON_1 paid.")];
    project
        .edit_all(&mut d, &again, &[(10..24, 26)])
        .expect("again");
    assert_eq!(d.state.text, "The end.\n\nPERSON_1 paid.\n\nPERSON_1 paid.");
    assert_eq!(d.real_text(), "The end.\n\nAnn Lee paid.\n\nAnn Lee paid.");
    let ids: Vec<_> = d.state.places.iter().map(|place| place.id).collect();
    assert!(ids[0] != ids[1] && d.state.once.is_empty(), "{:?}", d.state);
}
