use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Hats {
    pub head: Option<String>,
    pub face: Option<String>,
    pub neck: Option<String>,
    pub feet: Option<String>,
}

impl Hats {
    pub fn get(&self, part: usize) -> Option<&String> {
        [&self.head, &self.face, &self.neck, &self.feet][part.min(3)].as_ref()
    }

    pub fn set(&mut self, part: usize, v: Option<String>) {
        let slot = match part {
            0 => &mut self.head,
            1 => &mut self.face,
            2 => &mut self.neck,
            _ => &mut self.feet,
        };
        *slot = v;
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Last {
    pub text: String,
    pub from: String,
    pub name: Option<String>,
    pub at: i64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Mate {
    pub id: String,
    pub name: String,
    pub job: String,
    pub rules: String,
    pub model: Option<String>,
    pub access: String,
    pub allowed: String,
    pub first: bool,
    pub look: String,
    pub colour: String,
    pub hats: Hats,
    pub fur: String,
    pub state: String,
    pub doing: Option<String>,
    pub last: Option<Last>,
    pub unread: u32,
    pub ready: bool,
}

impl Mate {
    pub fn busy(&self) -> bool {
        self.state == "working"
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Everyone {
    pub count: u32,
    pub last: Option<Last>,
    pub unread: u32,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Crew {
    pub mates: Vec<Mate>,
    pub everyone: Everyone,
    pub tasks: u32,
    pub project: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Away {
    pub mates: Vec<Mate>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(default)]
pub struct Step {
    pub title: String,
    pub kind: String,
    pub ok: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(default)]
pub struct Steps {
    pub said: String,
    pub list: Vec<Step>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(default)]
pub struct Person {
    pub id: String,
    pub name: String,
    pub look: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(default)]
pub struct Check {
    pub label: String,
    pub detail: String,
    pub ok: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(default)]
pub struct Shot {
    pub path: String,
    pub label: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(default)]
pub struct Card {
    pub kind: String,
    pub goal: String,
    pub project: Option<String>,
    pub people: Vec<Person>,
    pub started: Option<String>,
    pub choices: Vec<String>,
    pub checks: Vec<Check>,
    pub title: String,
    pub at: Option<i64>,
    pub pictures: Vec<Shot>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(default)]
pub struct Msg {
    pub id: String,
    pub from: String,
    pub name: String,
    pub text: String,
    pub at: i64,
    pub reply_to: Option<String>,
    pub mentions: Vec<String>,
    pub steps: Option<Steps>,
    pub card: Option<Card>,
}

impl Msg {
    pub fn mine(&self) -> bool {
        self.from == "you"
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Answering {
    pub id: String,
    pub name: String,
    pub doing: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Chat {
    pub with: String,
    pub messages: Vec<Msg>,
    pub more: bool,
    pub answering: Vec<Answering>,
    pub count: u32,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Colour {
    pub fur: String,
    pub name: String,
    pub colour: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Thing {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Looks {
    pub colours: Vec<Colour>,
    pub head: Vec<Thing>,
    pub face: Vec<Thing>,
    pub neck: Vec<Thing>,
    pub feet: Vec<Thing>,
}

impl Looks {
    pub fn part(&self, i: usize) -> &[Thing] {
        match i {
            0 => &self.head,
            1 => &self.face,
            2 => &self.neck,
            _ => &self.feet,
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct TaskRow {
    pub id: String,
    pub title: String,
    pub goal: String,
    pub project: Option<String>,
    pub state: String,
    pub started: Option<i64>,
    pub now: Option<String>,
    pub people: u32,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Tasks {
    pub tasks: Vec<TaskRow>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Leg {
    pub id: String,
    pub name: String,
    pub look: String,
    pub state: String,
    pub said: String,
    pub doing: Option<String>,
    pub seconds: Option<i64>,
    pub files: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Relay {
    pub id: String,
    pub title: String,
    pub goal: String,
    pub project: Option<String>,
    pub state: String,
    pub reason: String,
    pub started: Option<i64>,
    pub people: Vec<Leg>,
    pub files: Vec<String>,
    pub session: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub pausing: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Picture {
    pub data: String,
    #[serde(rename = "type")]
    pub kind: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Account {
    pub id: String,
    pub name: String,
    pub works: bool,
    pub models: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Accounts {
    pub accounts: Vec<Account>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_real_put_away_list_reads() {
        let raw = r##"{"mates":[{"id":"crew:keeper","name":"Keeper","job":"Watches scope and risks","rules":"","model":null,"access":"read","allowed":"Only read","first":true,"look":"keeper","colour":"#7060CF","hats":{"neck":null,"feet":null,"face":null,"head":"cap"},"fur":"fur-violet","state":"idle","doing":null,"last":null,"unread":0,"ready":true}]}"##;
        let got: Away = serde_json::from_str(raw).unwrap();
        let m = &got.mates[0];
        assert_eq!((m.id.as_str(), m.name.as_str(), m.look.as_str(), m.ready), ("crew:keeper", "Keeper", "keeper", true));
        assert_eq!(m.hats.head.as_deref(), Some("cap"));
        assert!(serde_json::from_str::<Away>(r#"{"mates":[]}"#).unwrap().mates.is_empty());
    }
}
