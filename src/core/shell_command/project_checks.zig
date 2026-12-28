//! The checks a project runs on itself, such as its tests, type checks and
//! builds, which auto mode runs without asking the reviewer model. The review
//! policy clears them every time (`review_policy_template.txt`,
//! `always_clear`), so a review costs a model request before every test run
//! and never changes the answer.
//!
//! Each program lists the flags it may use. A flag that is not listed, such as
//! one that names a plugin, a config file or a program to run, sends the whole
//! command to review, and so does a path outside the folder it starts in. The
//! caller has already refused redirections and everything a shell expands.

const std = @import("std");
const command_lex = @import("command_lex.zig");

const Token = command_lex.ArgvToken;

/// What one program's check takes after its subcommand.
const Rules = struct {
    /// Flags that stand alone.
    flags: []const []const u8 = &.{},
    /// Flags whose value is the next word, which is a name and never a path.
    values: []const []const u8 = &.{},
    /// Flags written with their value, as `--tb=`.
    prefixes: []const []const u8 = &.{},
    /// The only words it takes that are not flags; null takes any path or
    /// name inside the folder.
    operands: ?[]const []const u8 = null,
    /// What may follow `--`; null refuses it.
    after_dashes: ?*const Rules = null,
};

const pytest: Rules = .{
    .flags = &.{ "-q", "-qq", "-v", "-vv", "-x", "-s", "-l", "-ra", "-rA", "-rf", "-rs", "--lf", "--ff", "--last-failed", "--failed-first", "--exitfirst", "--quiet", "--verbose", "--co", "--collect-only", "--no-header", "--no-summary", "--showlocals", "--version" },
    .values = &.{ "-k", "-m", "-n" },
    .prefixes = &.{ "--tb=", "--maxfail=", "--durations=", "--color=", "--timeout=" },
};
const unittest: Rules = .{
    .flags = &.{ "-v", "-q", "-f", "-b", "--verbose", "--quiet", "--failfast", "--buffer" },
    .values = &.{"-k"},
};
const unittest_discover: Rules = .{
    .flags = unittest.flags,
    .values = &.{ "-k", "-s", "-t", "-p" },
};
const names_only: Rules = .{};

const libtest: Rules = .{
    .flags = &.{ "--nocapture", "--exact", "--ignored", "--include-ignored", "--list", "-q", "--quiet" },
    .prefixes = &.{"--test-threads="},
};
const lint_levels: Rules = .{ .values = &.{ "-D", "-W", "-A" }, .operands = &.{} };
const fmt_check: Rules = .{ .flags = &.{"--check"}, .operands = &.{} };

const cargo_flags = [_][]const u8{ "--release", "--all", "--workspace", "--all-targets", "--all-features", "--no-default-features", "--locked", "--offline", "--lib", "--bins", "--tests", "--examples", "--no-run", "--no-fail-fast", "--no-deps", "--doc", "-q", "--quiet", "-v", "--verbose" };
const cargo_values = [_][]const u8{ "-p", "--package", "--test", "--bin", "--example", "--features", "-j", "--jobs" };
const cargo_prefixes = [_][]const u8{ "--package=", "--test=", "--bin=", "--example=", "--features=", "--jobs=", "--message-format=" };

fn cargoRules(comptime after_dashes: ?*const Rules, comptime operands: ?[]const []const u8) Rules {
    return .{ .flags = &cargo_flags, .values = &cargo_values, .prefixes = &cargo_prefixes, .operands = operands, .after_dashes = after_dashes };
}

const go_flags: Rules = .{
    .flags = &.{ "-v", "-race", "-short", "-cover", "-failfast", "-json", "-benchmem" },
    .values = &.{ "-run", "-count", "-timeout", "-bench", "-skip" },
    .prefixes = &.{ "-run=", "-count=", "-timeout=", "-bench=", "-skip=" },
};
const swift: Rules = .{
    .flags = &.{ "-v", "-q", "--quiet", "--verbose", "--parallel" },
    .values = &.{ "-c", "--configuration", "--filter", "--target", "--product" },
    .operands = &.{},
};
const make: Rules = .{
    .flags = &.{ "-s", "--silent", "-k", "--keep-going" },
    .operands = &.{ "test", "tests", "check", "lint", "build", "typecheck", "all" },
};
const node_test: Rules = .{ .flags = &.{"--test-only"}, .prefixes = &.{ "--test-name-pattern=", "--test-reporter=" } };

const Check = struct { program: []const u8, subcommand: []const u8, rules: *const Rules };

const checks = [_]Check{
    .{ .program = "cargo", .subcommand = "test", .rules = &cargoRules(&libtest, null) },
    .{ .program = "cargo", .subcommand = "check", .rules = &cargoRules(null, &.{}) },
    .{ .program = "cargo", .subcommand = "build", .rules = &cargoRules(null, &.{}) },
    .{ .program = "cargo", .subcommand = "clippy", .rules = &cargoRules(&lint_levels, &.{}) },
    .{ .program = "cargo", .subcommand = "fmt", .rules = &.{ .flags = &.{ "--check", "--all" }, .values = &.{"-p"}, .operands = &.{}, .after_dashes = &fmt_check } },
    .{ .program = "go", .subcommand = "test", .rules = &go_flags },
    .{ .program = "go", .subcommand = "vet", .rules = &names_only },
    .{ .program = "go", .subcommand = "build", .rules = &.{ .flags = &.{ "-v", "-race" } } },
    .{ .program = "swift", .subcommand = "test", .rules = &swift },
    .{ .program = "swift", .subcommand = "build", .rules = &swift },
    .{ .program = "node", .subcommand = "--test", .rules = &node_test },
    .{ .program = "node", .subcommand = "--check", .rules = &names_only },
};

/// Whether `words`, one command without its `2>&1`, is a check a project runs
/// on itself.
pub fn isProjectCheck(words: []const Token) bool {
    if (words.len == 0) return false;
    const program = words[0].value;
    if (isPython(program)) return isPythonCheck(words[1..]);
    if (std.mem.eql(u8, program, "pytest")) return allowed(words[1..], &pytest);
    // Plain `make` runs whatever the makefile lists first.
    if (std.mem.eql(u8, program, "make")) return words.len > 1 and allowed(words[1..], &make);
    if (words.len < 2) return false;
    for (&checks) |check| {
        if (std.mem.eql(u8, check.program, program) and std.mem.eql(u8, check.subcommand, words[1].value))
            return allowed(words[2..], check.rules);
    }
    return false;
}

/// `python`, `python3`, or `python3.12`, found on `PATH`.
fn isPython(program: []const u8) bool {
    if (!std.mem.startsWith(u8, program, "python")) return false;
    for (program["python".len..]) |byte| if (!std.ascii.isDigit(byte) and byte != '.') return false;
    return true;
}

fn isPythonCheck(words: []const Token) bool {
    if (words.len == 1) return std.mem.eql(u8, words[0].value, "--version") or std.mem.eql(u8, words[0].value, "-V");
    if (words.len < 2 or !std.mem.eql(u8, words[0].value, "-m")) return false;
    const module = words[1].value;
    const rest = words[2..];
    if (std.mem.eql(u8, module, "pytest")) return allowed(rest, &pytest);
    if (std.mem.eql(u8, module, "py_compile")) return rest.len > 0 and allowed(rest, &names_only);
    if (!std.mem.eql(u8, module, "unittest")) return false;
    if (rest.len > 0 and std.mem.eql(u8, rest[0].value, "discover")) return allowed(rest[1..], &unittest_discover);
    return allowed(rest, &unittest);
}

fn allowed(words: []const Token, rules: *const Rules) bool {
    var index: usize = 0;
    while (index < words.len) : (index += 1) {
        const word = words[index].value;
        if (word.len == 0) return false;
        if (std.mem.eql(u8, word, "--")) {
            const after = rules.after_dashes orelse return false;
            return allowed(words[index + 1 ..], after);
        }
        if (word[0] != '-') {
            if (rules.operands) |operands| {
                if (!contains(operands, word)) return false;
            } else if (!staysInside(word)) return false;
            continue;
        }
        if (contains(rules.flags, word)) continue;
        if (contains(rules.values, word)) {
            index += 1;
            if (index == words.len or !staysInside(words[index].value)) return false;
            continue;
        }
        for (rules.prefixes) |prefix| {
            if (std.mem.startsWith(u8, word, prefix) and staysInside(word[prefix.len..])) break;
        } else return false;
    }
    return true;
}

fn contains(list: []const []const u8, word: []const u8) bool {
    for (list) |entry| if (std.mem.eql(u8, entry, word)) return true;
    return false;
}

/// Whether a word names something at or below the folder the command runs in,
/// or is no path at all. `@file` is a list of more arguments, and a word that
/// starts with `-` is a flag in a value's place.
fn staysInside(word: []const u8) bool {
    if (word.len == 0 or word[0] == '/' or word[0] == '@' or word[0] == '-' or word[0] == '\\') return false;
    if (word.len > 1 and word[1] == ':') return false;
    var parts = std.mem.splitAny(u8, word, "/\\");
    while (parts.next()) |part| if (std.mem.eql(u8, part, "..")) return false;
    return true;
}

/// `cd` to one folder at or below `root`.
pub fn changesDirectoryInside(words: []const Token, root: []const u8) bool {
    if (words.len != 2 or !std.mem.eql(u8, words[0].value, "cd")) return false;
    const target = words[1].value;
    if (staysInside(target)) return true;
    if (root.len < 2 or !std.mem.startsWith(u8, target, root)) return false;
    const below = target[root.len..];
    if (below.len == 0) return true;
    if (below[0] != '/') return false;
    return below.len == 1 or staysInside(below[1..]);
}

/// `tail`, `head`, `wc`, or `grep` that reads only what is piped into it.
pub fn isOutputFilter(words: []const Token) bool {
    if (words.len == 0) return false;
    const program = words[0].value;
    const args = words[1..];
    if (std.mem.eql(u8, program, "wc")) {
        for (args) |arg| if (!contains(&.{ "-l", "-w", "-c" }, arg.value)) return false;
        return true;
    }
    if (std.mem.eql(u8, program, "head") or std.mem.eql(u8, program, "tail")) {
        if (args.len == 0) return true;
        if (args.len == 2) return std.mem.eql(u8, args[0].value, "-n") and isDigits(args[1].value);
        const only = args[0].value;
        if (args.len != 1 or only.len < 2 or only[0] != '-') return false;
        return isDigits(if (only[1] == 'n') only[2..] else only[1..]);
    }
    if (!std.mem.eql(u8, program, "grep")) return false;
    // One pattern and flags that take no value: a second word would be a file.
    var patterns: usize = 0;
    for (args) |arg| {
        if (arg.value.len > 0 and arg.value[0] == '-') {
            if (arg.value.len < 2) return false;
            for (arg.value[1..]) |flag| if (std.mem.findScalar(u8, "Eivnco", flag) == null) return false;
        } else patterns += 1;
    }
    return patterns == 1;
}

fn isDigits(value: []const u8) bool {
    if (value.len == 0) return false;
    for (value) |byte| if (!std.ascii.isDigit(byte)) return false;
    return true;
}
