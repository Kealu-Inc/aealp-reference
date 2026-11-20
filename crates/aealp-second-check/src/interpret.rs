//! The interpreter: it applies a compiled schema to a JSON value and lists every rule that the value breaks.
//!
//! The interpreter holds no rule of the AEALP exchanges. Every rule it applies is read from a schema.

use serde_json::{Map, Value};

use crate::schema::{Registry, Schema};
use crate::violation::{Finding, Path, Reason, Violation};

/// Judges `instance` against `root` and returns every violation, in the order in which the rules were applied.
pub fn validate(registry: &Registry, root: &Schema, instance: &Value) -> Vec<Violation> {
    let mut violations = Vec::new();
    let mut path = Path::root();
    Interpreter { registry }.check(root, instance, &mut path, &mut violations);
    violations
}

struct Interpreter<'a> {
    registry: &'a Registry,
}

impl Interpreter<'_> {
    fn check(&self, schema: &Schema, instance: &Value, path: &mut Path, out: &mut Vec<Violation>) {
        self.check_reference(schema, instance, path, out);
        self.check_combinators(schema, instance, path, out);
        check_value(schema, instance, path, out);
        match instance {
            Value::String(text) => check_string(schema, text, path, out),
            Value::Array(entries) => self.check_array(schema, entries, path, out),
            Value::Object(members) => self.check_object(schema, members, path, out),
            Value::Null | Value::Bool(_) | Value::Number(_) => {}
        }
    }

    fn passes(&self, schema: &Schema, instance: &Value, path: &mut Path) -> bool {
        let mut found = Vec::new();
        self.check(schema, instance, path, &mut found);
        found.is_empty()
    }

    fn check_reference(
        &self,
        schema: &Schema,
        instance: &Value,
        path: &mut Path,
        out: &mut Vec<Violation>,
    ) {
        let Some(reference) = &schema.reference else {
            return;
        };
        match self.registry.resolve(reference) {
            Some(target) => self.check(target, instance, path, out),
            None => out.push(Violation::invalid(
                path,
                Reason::UnresolvedReference(reference.target.clone()),
            )),
        }
    }

    fn check_combinators(
        &self,
        schema: &Schema,
        instance: &Value,
        path: &mut Path,
        out: &mut Vec<Violation>,
    ) {
        for branch in &schema.all_of {
            self.check(branch, instance, path, out);
        }
        if !schema.any_of.is_empty() {
            self.check_any_of(schema, instance, path, out);
        }
        if let Some(negated) = &schema.not {
            if self.passes(negated, instance, path) {
                out.push(Violation::invalid(path, Reason::ForbiddenValue));
            }
        }
        if let Some(conditional) = &schema.conditional {
            if self.passes(&conditional.condition, instance, path) {
                if let Some(then) = &conditional.then {
                    self.check(then, instance, path, out);
                }
            }
        }
    }

    /// Reports one violation at the value itself when no alternative holds.
    ///
    /// When every alternative fails only for want of members, the value lacks what any one of them asks for, and
    /// that is the same finding as a missing member. A list of the members of each alternative would be noise.
    fn check_any_of(
        &self,
        schema: &Schema,
        instance: &Value,
        path: &mut Path,
        out: &mut Vec<Violation>,
    ) {
        let mut failures = Vec::new();
        for branch in &schema.any_of {
            let mut found = Vec::new();
            self.check(branch, instance, path, &mut found);
            if found.is_empty() {
                return;
            }
            failures.extend(found);
        }
        let only_absences = failures
            .iter()
            .all(|failure| failure.finding == Finding::Missing);
        let finding = if only_absences {
            Finding::Missing
        } else {
            Finding::Invalid(Reason::NoAlternativeMatched)
        };
        out.push(Violation::new(path, finding));
    }

    fn check_array(
        &self,
        schema: &Schema,
        entries: &[Value],
        path: &mut Path,
        out: &mut Vec<Violation>,
    ) {
        if let Some(minimum) = schema.min_items {
            if entries.len() < minimum {
                let finding = if entries.is_empty() {
                    Finding::Empty
                } else {
                    Finding::Invalid(Reason::TooFewItems { minimum })
                };
                out.push(Violation::new(path, finding));
            }
        }
        let Some(item_schema) = &schema.items else {
            return;
        };
        for (index, entry) in entries.iter().enumerate() {
            path.push_index(index);
            self.check(item_schema, entry, path, out);
            path.pop();
        }
    }

    fn check_object(
        &self,
        schema: &Schema,
        members: &Map<String, Value>,
        path: &mut Path,
        out: &mut Vec<Violation>,
    ) {
        for name in &schema.required {
            if !members.contains_key(name) {
                out.push(Violation::new(&path.with_key(name), Finding::Missing));
            }
        }
        for (name, member_schema) in &schema.properties {
            if let Some(member) = members.get(name) {
                path.push_key(name);
                self.check(member_schema, member, path, out);
                path.pop();
            }
        }
    }
}

/// Applies `type`, `const` and `enum`, which hold for a value of any type.
fn check_value(schema: &Schema, instance: &Value, path: &Path, out: &mut Vec<Violation>) {
    if let Some(type_name) = schema.type_name {
        if !type_name.matches(instance) {
            out.push(Violation::invalid(path, Reason::ExpectedType(type_name)));
        }
    }
    if let Some(constant) = &schema.constant {
        if !same_json(constant, instance) {
            out.push(Violation::invalid(
                path,
                Reason::ExpectedValue(constant.clone()),
            ));
        }
    }
    if let Some(options) = &schema.enumeration {
        if !options.iter().any(|option| same_json(option, instance)) {
            out.push(Violation::invalid(
                path,
                Reason::ExpectedOneOf(options.clone()),
            ));
        }
    }
}

/// Applies `minLength`, `pattern` and `format`, which hold for a string.
fn check_string(schema: &Schema, text: &str, path: &Path, out: &mut Vec<Violation>) {
    if let Some(minimum) = schema.min_length {
        let length = text.chars().count();
        if length < minimum {
            let finding = if length == 0 {
                Finding::Empty
            } else {
                Finding::Invalid(Reason::TooShort { minimum })
            };
            out.push(Violation::new(path, finding));
        }
    }
    if let Some(pattern) = &schema.pattern {
        if !pattern.regex.is_match(text) {
            out.push(Violation::invalid(
                path,
                Reason::PatternMismatch(pattern.source.clone()),
            ));
        }
    }
    if let Some(format) = schema.format {
        if !format.accepts(text) {
            out.push(Violation::invalid(path, Reason::NotValidFormat(format)));
        }
    }
}

/// Compares two JSON values as JSON Schema does: numbers by value, so that `1` and `1.0` are one value.
fn same_json(left: &Value, right: &Value) -> bool {
    match (left, right) {
        // Two integers are compared exactly, because a float cannot hold every large integer.
        (Value::Number(a), Value::Number(b)) => {
            a == b || ((a.is_f64() || b.is_f64()) && a.as_f64() == b.as_f64())
        }
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(x, y)| same_json(x, y))
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len()
                && a.iter()
                    .all(|(key, x)| b.get(key).is_some_and(|y| same_json(x, y)))
        }
        _ => left == right,
    }
}

#[cfg(test)]
mod tests;
