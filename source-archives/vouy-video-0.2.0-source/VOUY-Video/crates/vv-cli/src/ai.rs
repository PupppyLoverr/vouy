//! The built-in AI on the command line: connections, and a talk about a project.

mod interrupt;
mod terminal;

use crate::{Done, Options, options, permit, start};
use std::io::Write;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use vv_ai::Focus;
use vv_connect::ai::book::LEAST;
use vv_connect::ai::{Book, Budget, Entry, Group, LinkOptions, ModelInfo, Next, Origin, Protocol, SignIn, Start, State, Tried, Usage, Walk, like_a_key, preset, presets, thousands};
use vv_connect::credentials::Store;
use vv_engine::Folders;
use vv_tools::assistant::{Controls, Ending, Event, Limits, Line, Question, Talk, says};

pub(crate) const HELP: &str = "\
Built-in AI, with a key of your own or a model on this computer
  ai services                   The services to pick from, and the page where each key is made
  ai connect <service>          Set one up. It asks for your key without showing it, reads the list of
                                models, tries the one you choose and works with it from then on
      --model <id>              Do not ask which model
      --key-stdin               Read the key from standard input
      --key-env <VARIABLE>      Read the key from this variable at each request and keep it nowhere
      --address <address>       For another address, or for the part of an address that is yours
      --name <text>             Have the same service twice
      --protocol <id>           When the service does not say how it wants to be spoken to
      --tokens <n> --money <n>  What one job may use. A service outside this computer needs one of them
  ai                            List your connections and what is known of each
  ai key <name>                 Give a new key. The old one stays until the service took the new one
      --key-stdin --model <id>
      --forget                  Remove the key. --all says yes when something else uses it too
  ai models <name>              Ask the service which models it has, and what it says of each
  ai try <name>                 Send the smallest request and say what came back
  ai use <name>                 Choose the connection that the built-in AI works with
  ai set <name>                 Change a connection. This sends nothing
      --model <id> --address <address> --protocol <id> --key-stdin --key-env <VARIABLE>
      --tokens <n> --money <n>  The budget of one job, 0 for none. Giving one leaves the other as it is
      --steps <n> --minutes <n> The most requests and the most time of one job, 0 for the usual
      --longest <n>             The most tokens of one answer, 0 for what the model can write
      --context <n>             The tokens the model reads at once, when you know it. 0 takes your word back
      --sees <yes|no> --tools <yes|no>
                                What the model can do, when you know better than its service
      --price-in <n> --price-out <n> --price-cached <n> --currency <code>
                                Prices for a million tokens, when you know them
      --extra <json>            Fields to add to each request. null takes one away
  ai link <address or file>     Make a connection from an address or from a file that describes one, and send nothing
      --name <text> --protocol <id> --model <id> --key-stdin --key-env <VARIABLE>
  ai remove <name>
  ai ask <request>              One job in a project. It prints each step, and what was used
      --project <file>          The film. It is saved after each step that changes it, and kept as it was before
      --with <name>             Use this connection, not the chosen one
      --tokens, --money, --steps, --minutes, --longest
                                Limits for this job only
      --resume                  Go on with the job that waits, with no new request and with the limits it had.
                                Ctrl+C leaves a job so that it waits
      --raw                     Print each call and its answer as they are, too
      --folder <folder> --allow <a,b>
                                As for mcp
  ai talk [--project <file>]    Print the talk of a project and what it used
      --clear                   Forget it
      --raw                     Print each call and its answer as they are, too
";

pub(crate) fn run(args: &[String]) -> Done {
    let (command, rest) = args.split_first().map_or(("list", args), |(c, r)| (c.as_str(), r));
    if command == "help" || args.iter().any(|a| a == "--help" || a == "-h") {
        print!("{HELP}");
        return Ok(());
    }
    match command {
        "list" => list(),
        "services" => services(),
        "connect" => connect(rest),
        "key" => key(rest),
        "link" => link(rest),
        "set" => set(rest),
        "models" => models(rest),
        "try" => try_out(rest),
        "use" => choose(rest),
        "remove" => remove(rest),
        "ask" => ask(rest),
        "talk" => talk(rest),
        other => Err(format!("There is no command ai {other}. See them all with: ai help")),
    }
}

fn book() -> Book {
    Book::open(Arc::new(Store::open(Folders::standard().config)))
}

fn told<T>(r: Result<T, vv_connect::ConnectError>) -> Result<T, String> {
    r.map_err(|e| e.to_string())
}

fn name(words: &[String]) -> Result<String, String> {
    // Names have spaces, and people forget the quotation marks.
    match words.join(" ") {
        said if said.is_empty() => Err("Name a connection. Use ai to see them.".into()),
        said if like_a_key(&said) => Err(BARE_KEY.into()),
        said => Ok(said),
    }
}

/// Said without the words of the person, so that the key does not stand on the screen once more.
const BARE_KEY: &str = "That looks like a key. Name the service or the connection here, and the key is asked for without showing it. What was typed as a command may stay in the history of your terminal, so make a new key if others can read that.";

fn key_from_stdin() -> Result<String, String> {
    let mut line = String::new();
    std::io::stdin().read_line(&mut line).map_err(|e| e.to_string())?;
    let key = line.trim().to_owned();
    if key.is_empty() { Err("No key came on standard input.".into()) } else { Ok(key) }
}

fn number<T: std::str::FromStr>(o: &Options, key: &str) -> Result<Option<T>, String> {
    o.value(key).map(|v| v.replace(['_', ','], "").parse().map_err(|_| format!("--{key} needs a number."))).transpose()
}

fn yes_or_no(o: &Options, key: &str) -> Result<Option<bool>, String> {
    match o.value(key) {
        Some("yes") => Ok(Some(true)),
        Some("no") => Ok(Some(false)),
        Some(_) => Err(format!("--{key} takes yes or no.")),
        None => Ok(None),
    }
}

fn protocol(o: &Options) -> Result<Option<Protocol>, String> {
    let all = || Protocol::ALL.map(|p| p.id()).join(", ");
    o.value("protocol").map(|id| Protocol::named(id).ok_or_else(|| format!("There is no protocol {id}. There are: {}.", all()))).transpose()
}

/// The budget with what was given put in, or None when nothing was given.
fn budget(o: &Options, old: &Budget) -> Result<Option<Budget>, String> {
    let (tokens, money) = (number::<u64>(o, "tokens")?, number::<f64>(o, "money")?);
    if money.is_some_and(|m| !m.is_finite() || m < 0.0) {
        return Err("--money needs an amount.".into());
    }
    let new = Budget { tokens: tokens.map_or(old.tokens, |t| Some(t).filter(|t| *t > 0)), money: money.map_or(old.money, |m| Some(m).filter(|m| *m > 0.0)) };
    Ok((tokens.is_some() || money.is_some()).then_some(new))
}

fn describe(book: &Book, e: &Entry) {
    let c = &e.connection;
    let model = if c.model.is_empty() { format!("no {} chosen", c.model_word()) } else { format!("{} {}", c.model_word(), c.model) };
    let place = Some(c.base()).filter(|b| !b.is_empty()).unwrap_or_else(|| "this computer".into());
    println!("{}  ({}, {place}, {model})", c.name, c.protocol.id());
    let said = |t: &Tried| if t.said.is_empty() { String::new() } else { format!(": {}", t.said) };
    println!("    {}{}", e.status(), e.trouble.as_ref().or(e.tried.as_ref()).map(said).unwrap_or_default());
    if let Some(before) = e.tried.as_ref().filter(|_| e.trouble.is_some()) {
        println!("    When it was tried before that: {}", before.said);
    }
    if let Ok(key) = book.key(&c.name)
        && c.sign_in != SignIn::None
    {
        let what = match (key.kept, key.waiting) {
            (_, true) => format!("a new one waits to be tried with: ai try \"{}\"", c.name),
            (true, _) => "kept with your other keys on this computer.".into(),
            (false, _) if c.key_slot().is_some() => "none yet.".into(),
            _ => key.place,
        };
        println!("    Key: {what}");
    }
    let answer = |known: Option<bool>, unknown: &'static str| match known {
        Some(true) => "yes",
        Some(false) => "no",
        None => unknown,
    };
    let budget = match (e.budget.tokens, e.budget.money) {
        (None, None) if c.local() => "none needed, the address is on this computer".to_owned(),
        (None, None) => "not set, so nothing is sent".to_owned(),
        (tokens, money) => [tokens.map(|t| format!("{} tokens", thousands(t))), money.map(|m| format!("{m:.2} {}", c.prices.currency()))].into_iter().flatten().collect::<Vec<_>>().join(" and "),
    };
    let prices = match (c.prices.input, c.prices.output) {
        (Some(i), Some(o)) => format!("{i} in and {o} out for a million tokens, in {} (from {})", c.prices.currency(), if c.prices.source.is_empty() { "you" } else { &c.prices.source }),
        _ => "unknown".to_owned(),
    };
    let reads = c.abilities.context.map(|n| format!(" Reads {} tokens at once.", thousands(n))).unwrap_or_default();
    println!("    Uses tools: {}. Sees pictures: {}.{reads}", answer(c.abilities.tools, "unknown"), answer(c.abilities.pictures, "unknown, so it gets words"));
    println!("    Prices: {prices}.");
    let longest = e.longest.map(|n| format!(", and {} tokens in one answer", thousands(n))).unwrap_or_default();
    println!("    One job: budget {budget}; at most {} requests and {} minutes{longest}.", e.steps(), e.minutes());
}

fn list() -> Done {
    let book = book();
    let chosen = book.chosen().map(|e| e.connection.name);
    let (new, own): (Vec<Entry>, Vec<Entry>) = book.list().into_iter().partition(|e| e.origin == Origin::Preset);
    for e in &own {
        describe(&book, e);
        if chosen.as_deref() == Some(e.connection.name.as_str()) {
            println!("    This is the one the built-in AI works with.");
        }
    }
    if own.is_empty() {
        println!("The built-in AI has no connection yet. It needs a key of yours for a service, or a model on this computer.");
    }
    if !new.is_empty() {
        println!("\nReady to set up with ai connect: {}, or an address of your own.", new.iter().map(|e| e.connection.name.as_str()).collect::<Vec<_>>().join(", "));
    }
    if own.iter().any(|e| e.connection.key_slot().is_some()) {
        println!("{}", book.store().backend());
    }
    println!("A file named {} is read as a connection when it is there.", book.link_file().display());
    if let Some(problem) = book.problem() {
        println!("{problem}");
    }
    Ok(())
}

fn services() -> Done {
    for (group, title) in [
        (Group::Cloud, "Services that need a key of yours"),
        (Group::ThisComputer, "Programs on this computer, with no key"),
        (Group::OwnAddress, "An address of your own"),
    ] {
        println!("{title}");
        for p in presets().iter().filter(|p| p.group == group) {
            println!("  {}\n      {}", p.name(), p.about);
            if !p.key_page.is_empty() {
                println!("      Key: {}", p.key_page);
            }
            if group == Group::Cloud {
                println!("      Free use: {} (Read on {}.)", p.free.text, p.free.read_on);
            }
            if !p.note.is_empty() {
                println!("      {}", p.note);
            }
        }
        println!();
    }
    println!("This comes from the pages of the services. Nothing here was tried yet. Set one up with: ai connect <service>");
    Ok(())
}

/// What the person does next, with the command for it.
fn next_words(walk: &Walk) -> String {
    way(&walk.entry.connection.name, walk.next)
}

fn way(name: &str, next: Next) -> String {
    match next {
        Next::Address => format!("Correct the address with: ai connect \"{name}\" --address <address>"),
        Next::Key => format!("Give the key with: ai key \"{name}\""),
        Next::Model => format!("Choose one with: ai connect \"{name}\" --model <name>"),
        Next::Service => format!("That is settled at the service itself. Then: ai try \"{name}\""),
        Next::Program => format!("Start it, then: ai connect \"{name}\""),
        Next::Again => format!("Try again with: ai try \"{name}\""),
        Next::Budget => format!("Set what one job may use with: ai set \"{name}\" --tokens <n>"),
        Next::Done => String::new(),
    }
}

/// The whole way from a service and a key to a model that was tried. With `keep` the connection stays with its model.
fn walk(book: &Book, start: &Start, o: &Options, keep: bool) -> Result<Walk, String> {
    let go = || true;
    let mut walk = told(book.begin_with(start, o.value("key-env"), &go))?;
    let mut tries = 0;
    while walk.next == Next::Key && terminal::here() && !o.is("key-stdin") && o.value("key-env").is_none() && tries < 3 {
        println!("{}", walk.said);
        let key = terminal::hidden("Key (it is not shown):")?;
        walk = told(book.begin(&Start { key: Some(key), ..start.clone() }, &go))?;
        tries += 1;
    }
    println!("{}", walk.said);
    let mut model = o.value("model").map(str::to_owned);
    while walk.next == Next::Model {
        let c = &walk.entry.connection;
        let chosen = match model.take() {
            Some(model) => model,
            None if !c.model.is_empty() && walk.state.is_none() && (keep || !terminal::here()) => String::new(),
            None if terminal::here() && (!walk.models.is_empty() || walk.state == Some(State::NoModel)) => {
                // A model that was just found wanting is not offered again as the usual one.
                let now = if walk.state.is_none() || walk.entry.reached() { c.model.as_str() } else { "" };
                terminal::pick(&walk.models, c.model_word(), now)?
            }
            None => {
                walk.models.iter().for_each(|m| println!("  {}  {}", m.id, m.line()));
                return Err(next_words(&walk));
            }
        };
        println!("Trying it with the smallest request.");
        let models = std::mem::take(&mut walk.models);
        walk = told(book.finish(&walk.entry.connection.name, &chosen, &go))?;
        if walk.models.is_empty() {
            walk.models = models;
        }
        println!("{}", walk.said);
    }
    if walk.state == Some(State::Answers) { Ok(walk) } else { Err(next_words(&walk)) }
}

fn connect(args: &[String]) -> Done {
    let o = options(args, &["model", "key-env", "address", "name", "protocol", "tokens", "money"], &["key-stdin"], &[])?;
    let book = book();
    let asked = o.words.join(" ");
    if asked.is_empty() {
        return Err("Name a service. See them with: ai services".into());
    }
    if like_a_key(&asked) {
        return Err(BARE_KEY.into());
    }
    // An address in the place of a service is one of the person's own.
    let own: Vec<Entry> = book.list().into_iter().filter(|e| e.origin != Origin::Preset).collect();
    let called = |name: &str| own.iter().find(|e| e.connection.name.eq_ignore_ascii_case(name)).cloned();
    let typed = (preset(&asked).is_none() && called(&asked).is_none() && asked.contains(['.', ':', '/'])).then(|| asked.clone());
    let kept = called(o.value("name").unwrap_or(&asked));
    let service = if typed.is_some() { "Another address".to_owned() } else { asked };
    let mut address = o.value("address").map(str::to_owned).or(typed);
    let found = preset(&service);
    if let Some(p) = found.filter(|p| p.needs_address() && address.is_none() && kept.is_none()) {
        if !terminal::here() {
            return Err(format!("{} needs --address. {}.", p.name(), p.address_hint));
        }
        address = Some(terminal::line(&format!("Address ({}):", p.address_hint))?);
    }
    let has_key = kept.as_ref().is_some_and(|e| book.key(&e.connection.name).is_ok_and(|k| k.kept || k.waiting));
    let mut key = None;
    if o.is("key-stdin") {
        key = Some(key_from_stdin()?);
    } else if found.is_some_and(|p| p.group == Group::OwnAddress && !p.needs_key()) && !has_key && kept.is_none() && o.value("key-env").is_none() && terminal::here() {
        key = Some(terminal::hidden("Key (it is not shown), or only Enter when it needs none:")?);
    }
    let start = Start { preset: service, name: o.value("name").map(str::to_owned), address, protocol: protocol(&o)?, key };
    let walk = walk(&book, &start, &o, false)?;
    let name = walk.entry.connection.name.clone();
    let mut limits = budget(&o, &walk.entry.budget)?;
    if limits.is_none() && walk.next == Next::Budget && terminal::here() {
        limits = loop {
            let typed = terminal::line("The most tokens one job may use, such as 300,000 (Enter for later):")?;
            if typed.is_empty() {
                break None;
            }
            match typed.replace([',', '_', ' ', '.'], "").parse::<u64>() {
                Ok(tokens) if tokens > 0 => break Some(Budget { tokens: Some(tokens), money: None }),
                _ => eprintln!("That is not a number."),
            }
        };
    }
    told(book.set_limits(&name, limits, None, None))?;
    let entry = told(book.choose(&name))?;
    println!();
    describe(&book, &entry);
    chosen(&entry);
    Ok(())
}

/// Says that a connection was chosen, and what is still missing before it can edit.
fn chosen(entry: &Entry) {
    let name = &entry.connection.name;
    match entry.ready() {
        Ok(()) => println!("The built-in AI now works with {name}. Ask it with: ai ask \"<request>\" --project <file>"),
        Err(why) => println!("{name} is chosen, but it cannot work yet. {why}"),
    }
}

fn key(args: &[String]) -> Done {
    let o = options(args, &["model"], &["key-stdin", "forget", "all"], &[])?;
    let (book, name) = (book(), name(&o.words)?);
    let entry = told(book.get(&name))?;
    let name = entry.connection.name.clone();
    if o.is("forget") {
        let key = told(book.key(&name))?;
        if !key.also_for.is_empty() && !o.is("all") {
            return Err(format!("The same key is used by: {}. They lose it too. Add --all to remove it all the same.", key.also_for.join("; ")));
        }
        told(book.forget_key(&name))?;
        println!("{}", if key.kept || key.waiting { format!("The key of {name} is removed.") } else { format!("There was no key of {name} here. {}", key.place) });
        return Ok(());
    }
    let key = if o.is("key-stdin") {
        key_from_stdin()?
    } else if terminal::here() {
        if let Some(p) = preset(&entry.preset).or_else(|| preset(&name)).filter(|p| !p.key_page.is_empty()) {
            println!("You make a key at {}", p.key_page);
        }
        terminal::hidden("Key (it is not shown):")?
    } else {
        return Err("Give the key with --key-stdin.".into());
    };
    let walk = walk(&book, &Start { preset: name, key: Some(key), ..Start::default() }, &o, true)?;
    println!();
    describe(&book, &walk.entry);
    Ok(())
}

fn link(args: &[String]) -> Done {
    let o = options(args, &["name", "protocol", "model", "key-env"], &["key-stdin"], &[])?;
    let what = o.words.first().ok_or("Give an address, or a file that describes a connection.")?;
    let link = LinkOptions {
        name: o.value("name").map(str::to_owned),
        protocol: protocol(&o)?,
        model: o.value("model").map(str::to_owned),
        key: if o.is("key-stdin") { Some(key_from_stdin()?) } else { None },
        key_variable: o.value("key-env").map(str::to_owned),
    };
    let book = book();
    let entry = told(book.link(what, &link))?;
    describe(&book, &entry);
    println!("\nNothing was sent yet. Next: ai try \"{}\"", entry.connection.name);
    Ok(())
}

fn set(args: &[String]) -> Done {
    let values = [
        "model", "address", "protocol", "key-env", "sees", "tools", "context", "tokens", "money", "steps", "minutes", "longest", "price-in", "price-out", "price-cached", "currency", "extra",
    ];
    let o = options(args, &values, &["key-stdin"], &[])?;
    let (book, name) = (book(), name(&o.words)?);
    let mut entry = told(book.get(&name))?;
    let name = entry.connection.name.clone();
    if let Some(address) = o.value("address").filter(|_| o.value("key-env").is_none()) {
        let mut moved = entry.connection.clone();
        moved.address = address.trim().to_owned();
        if book.would_take_the_key_along(&entry.connection, &moved) {
            return Err(format!("This is another address, and a key goes only to the one it was given for. Set it up again with: ai connect \"{name}\" --address {}", moved.address));
        }
    }
    if let Some(model) = o.value("model").map(str::trim).filter(|m| *m != entry.connection.model) {
        // What was known of the old model, and what it cost, says nothing about the new one.
        let c = &mut entry.connection;
        (c.model, c.abilities, c.prices) = (model.to_owned(), Default::default(), Default::default());
        entry = told(book.save(entry))?;
    }
    let c = &mut entry.connection;
    if let Some(address) = o.value("address") {
        c.address = address.trim().to_owned();
    }
    c.protocol = protocol(&o)?.unwrap_or(c.protocol);
    if let Some(variable) = o.value("key-env") {
        c.sign_in = SignIn::Env { variable: variable.to_owned() };
    }
    c.abilities.pictures = yes_or_no(&o, "sees")?.or(c.abilities.pictures);
    c.abilities.tools = yes_or_no(&o, "tools")?.or(c.abilities.tools);
    if let Some(context) = number::<u64>(&o, "context")? {
        c.abilities.context = Some(context).filter(|n| *n > 0);
    }
    let prices: [Option<f64>; 3] = [number(&o, "price-in")?, number(&o, "price-out")?, number(&o, "price-cached")?];
    if prices.iter().any(Option::is_some) || o.value("currency").is_some() {
        c.prices.input = prices[0].or(c.prices.input);
        c.prices.output = prices[1].or(c.prices.output);
        c.prices.cached_input = prices[2].or(c.prices.cached_input);
        c.prices.currency = o.value("currency").map_or(c.prices.currency.clone(), str::to_owned);
        c.prices.source = "you".into();
    }
    if let Some(extra) = o.value("extra") {
        let fields = serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(extra).map_err(|_| "--extra needs a JSON object, such as {\"top_p\": 0.9}.")?;
        for (key, value) in fields {
            if value.is_null() { drop(c.extra.remove(&key)) } else { drop(c.extra.insert(key, value)) }
        }
    }
    if let Some(longest) = number::<u64>(&o, "longest")? {
        entry.longest = Some(longest).filter(|n| *n > 0);
    }
    entry.budget = budget(&o, &entry.budget)?.unwrap_or(entry.budget);
    let usual = |n: Option<u32>, old: Option<u32>| n.map_or(old, |n| Some(n).filter(|n| *n > 0));
    entry.steps = usual(number(&o, "steps")?, entry.steps);
    entry.minutes = usual(number(&o, "minutes")?, entry.minutes);
    told(book.save(entry))?;
    if o.is("key-stdin") {
        told(book.set_key(&name, &key_from_stdin()?))?;
    }
    describe(&book, &told(book.get(&name))?);
    Ok(())
}

fn models(args: &[String]) -> Done {
    let all: Vec<ModelInfo> = told(book().models(&name(args)?))?;
    if all.is_empty() {
        println!("It answers but lists no model.");
    }
    for m in all {
        println!("{}  {}", m.id, Some(m.line()).filter(|l| !l.is_empty()).unwrap_or_else(|| "The service says nothing about it.".into()));
    }
    Ok(())
}

fn try_out(args: &[String]) -> Done {
    let book = book();
    let walk = told(book.finish(&name(args)?, "", &|| true))?;
    describe(&book, &walk.entry);
    // A new key that was refused leaves the old one in use, so what is kept can be better than what was just met.
    match walk.state {
        Some(State::Answers) => Ok(()),
        _ => Err(format!("{} {}", walk.said, next_words(&walk))),
    }
}

fn choose(args: &[String]) -> Done {
    chosen(&told(book().choose(&name(args)?))?);
    Ok(())
}

fn remove(args: &[String]) -> Done {
    let (book, name) = (book(), name(args)?);
    let key = book.key(&name).ok().filter(|k| k.kept);
    told(book.remove(&name))?;
    println!("{name} is removed.");
    if let Some(key) = key.filter(|k| !k.also_for.is_empty()) {
        println!("Its key stays, since it is used by: {}.", key.also_for.join("; "));
    }
    Ok(())
}

fn used(talk: &Talk, usage: &Usage) -> String {
    let estimated = if usage.estimated { ", partly estimated since the service did not count" } else { "" };
    let many = |n: u64, one: &str| if n == 1 { format!("1 {one}") } else { format!("{n} {one}s") };
    format!(
        "{} tokens in, {} out, {} read again from what the service kept, {}, {}{estimated}. Cost: {}.",
        usage.input + usage.cache_write,
        usage.output,
        usage.cached_input,
        many(usage.pictures, "picture"),
        many(usage.requests, "request"),
        talk.cost(usage)
    )
}

fn ask(args: &[String]) -> Done {
    // The film is saved step by step now. The word --save is taken as before, since scripts have it.
    let o = options(args, &["project", "with", "tokens", "money", "steps", "minutes", "longest", "folder", "allow"], &["save", "resume", "raw"], &[])?;
    let app = start(o.value("project"))?;
    permit(&app, &o)?;
    let book = Book::open(app.credentials.clone());
    let mut entry = which(&book, &o)?;
    entry.longest = number(&o, "longest")?.or(entry.longest);
    let mut talk = Talk::open(app.clone(), entry);
    talk.save_each_step(true);
    // A job that waits keeps the limits it was given, until the person gives others.
    let mut limits = talk.waiting().filter(|_| o.is("resume")).unwrap_or(Limits::of(talk.entry()));
    limits.budget = budget(&o, &limits.budget)?.unwrap_or(limits.budget);
    limits.steps = number(&o, "steps")?.unwrap_or(limits.steps);
    limits.minutes = number(&o, "minutes")?.unwrap_or(limits.minutes);
    let before = talk.usage().requests;
    let spoke = AtomicBool::new(false);
    let noted = std::sync::Mutex::new(vec![]);
    let running = std::sync::Mutex::new(None);
    let on = |e: Event| match e {
        Event::Text(text) => {
            spoke.store(true, Relaxed);
            print!("{text}");
            let _ = std::io::stdout().flush();
        }
        Event::Began { title, tool, arguments, .. } => {
            let p = app.session.project();
            eprintln!("\n> {}", says::says(&tool, &title, &arguments, None, true, &p));
            if o.is("raw") {
                eprintln!("  {tool} {arguments}");
            }
            // Told with the names of the film as it was, since a clip that is removed has none afterwards.
            let failed = says::says(&tool, &title, &arguments, Some(true), false, &p);
            *running.lock().unwrap() = Some((says::says(&tool, &title, &arguments, Some(false), false, &p), failed));
        }
        Event::Ended { failed, summary, pictures, .. } => {
            let (done, not) = running.lock().unwrap().take().unwrap_or_default();
            let seen = match pictures {
                0 => String::new(),
                1 => ". One picture went to the model".into(),
                n => format!(". {n} pictures went to the model"),
            };
            if failed { eprintln!("  {}", failure(&not, &summary)) } else { eprintln!("  {done}{seen}.") }
            if o.is("raw") {
                eprintln!("  {summary}");
            }
        }
        Event::Working { .. } | Event::Spent { .. } => {}
        Event::Note(note) => {
            eprintln!("\n[{note}]");
            noted.lock().unwrap().push(note);
        }
    };
    let controls = Controls::default();
    const ON: &str = "ai ask --resume, and the same --project";
    let ending = interrupt::watched(&controls, ON, || {
        if o.is("resume") {
            return talk.resume(Some(limits), &controls, &on);
        }
        let request = o.words.join(" ");
        let project = app.session.project();
        let focus = Focus { sequence: project.active().id, ..Focus::default() };
        talk.say(&request, &focus, limits, &controls, &on)
    });
    if spoke.load(Relaxed) {
        println!();
    }
    let unsaved = app.session.is_dirty() && (app.session.path().is_none() || app.session.save(None).is_err());
    if unsaved {
        app.session.keep_unsaved().map_err(|e| format!("The film could not be saved, and no copy could be kept: {e}"))?;
        let what = if app.session.path().is_none() { "The film is not in a file" } else { "What this job changed is not in the film file" };
        eprintln!("{what}. It is kept as unsaved work. The start page of the window offers it, and this lists it: call project_recent");
    }
    if let (Some(version), Some(path)) = (talk.kept_version(), app.session.path()) {
        eprintln!("The film as it was before is version {version}. To go back: call version_edit action=restore id={version} --project \"{}\" --save", path.display());
    }
    if talk.usage().requests > before {
        eprintln!("This talk used {}", used(&talk, &talk.usage()));
    }
    let name = talk.entry().connection.name.as_str();
    match ending {
        Ending::Done(_) => Ok(()),
        Ending::Paused => Err(format!("The job waits. Go on with: {ON}")),
        Ending::Stopped => Err("The job was stopped.".into()),
        Ending::Asks(question) => Err(format!("The job waits. Go on with: ai ask --resume{}, and the same --project", more(&question))),
        // What failed before anything was sent has not been said yet.
        Ending::Failed(why) if !noted.lock().unwrap().contains(&why) => Err(match missing(talk.entry(), &limits.budget) {
            Some(next) => format!("{why} {}", way(name, next)),
            None => why,
        }),
        Ending::Failed(_) => {
            Err(match talk.fault().map_or(Next::Again, |f| f.state.next()) {
                Next::Again | Next::Done | Next::Budget => format!("The job failed. Try again with: {ON}"),
                Next::Service => format!("The job failed. That is settled at the service itself. Then go on with: {ON}"),
                next => format!("The job failed. {}. Then go on with: {ON}", way(name, next)),
            })
        }
    }
}

/// A step that did not work, with the reason where one can be told.
fn failure(what: &str, summary: &str) -> String {
    match says::why(summary) {
        why if why.is_empty() => format!("{what}."),
        why => format!("{what}: {why}"),
    }
}

/// The option that lets a job go on after the app asked.
fn more(question: &Question) -> String {
    match question {
        Question::Budget { used, next, limits, .. } => {
            let least = used.tokens() + next;
            match limits.budget {
                Budget { tokens: None, money: Some(money) } => format!(" --money <more than {money:.2}>"),
                Budget { money: Some(money), .. } => format!(" --tokens <more than {}> --money <more than {money:.2}>", thousands(least)),
                _ => format!(" --tokens <more than {}>", thousands(least)),
            }
        }
        Question::NoPrices { .. } => " --tokens <n>".into(),
        Question::Steps { done, .. } => format!(" --steps <more than {done}>"),
        Question::Time { minutes } => format!(" --minutes <more than {minutes}>"),
        Question::Repeats { .. } => String::new(),
    }
}

/// What has to be put right before any job may start with this connection.
fn missing(entry: &Entry, budget: &Budget) -> Option<Next> {
    entry.ready_with(budget).err()?;
    let c = &entry.connection;
    Some(match entry.tried.as_ref().map(|t| t.state) {
        None => Next::Again,
        Some(State::Answers) if c.abilities.tools == Some(false) => Next::Model,
        Some(State::Answers) if c.abilities.context.is_some_and(|n| n < LEAST) => if c.read_more().is_empty() { Next::Model } else { Next::Again },
        Some(State::Answers) => Next::Budget,
        Some(state) => state.next(),
    })
}

fn which(book: &Book, o: &Options) -> Result<Entry, String> {
    match o.value("with") {
        Some(name) => told(book.get(name)),
        None => book.chosen().ok_or_else(|| "No connection is chosen. Set one up with ai connect, or choose one with ai use.".into()),
    }
}

fn talk(args: &[String]) -> Done {
    let o = options(args, &["project", "with"], &["clear", "raw"], &[])?;
    let app = start(o.value("project"))?;
    let book = Book::open(app.credentials.clone());
    let mut talk = Talk::open(app.clone(), which(&book, &o)?);
    if o.is("clear") {
        talk.clear();
        println!("The talk is forgotten. What it used stays counted for the project.");
    }
    for line in talk.lines() {
        match line {
            Line::Person { text } => println!("You: {text}"),
            Line::Assistant { text } => println!("AI: {text}"),
            Line::Step { title, tool, arguments, failed, summary, .. } => {
                let said = says::says(tool, title, arguments, *failed, false, &app.session.project());
                println!("  > {}", if *failed == Some(true) { failure(&said, summary) } else { format!("{said}.") });
                if o.is("raw") {
                    println!("    {tool} {arguments}\n    {summary}");
                }
            }
            Line::Note { text } => println!("  [{text}]"),
        }
    }
    if talk.waiting().is_some() {
        println!("A job waits. Go on with: ai ask --resume");
    }
    println!("This talk used {}", used(&talk, &talk.usage()));
    println!("The built-in AI used for this project in all {}", used(&talk, &talk.project_usage()));
    Ok(())
}
