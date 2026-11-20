//! The compiled form of the JSON Schema documents, and the registry that resolves references between them.
//!
//! A document is compiled once into a tree of typed keywords, so that a malformed schema, a keyword that this
//! program does not implement and a reference that leads nowhere all fail when the schemas are loaded, and
//! never while a record is judged.

use std::collections::BTreeMap;
use std::fmt;

use regex::Regex;
use serde_json::{Map, Value};

use crate::format::Format;

/// The seven type names of JSON Schema.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TypeName {
    Null,
    Boolean,
    Object,
    Array,
    Number,
    Integer,
    String,
}

impl TypeName {
    const ALL: [TypeName; 7] = [
        TypeName::Null,
        TypeName::Boolean,
        TypeName::Object,
        TypeName::Array,
        TypeName::Number,
        TypeName::Integer,
        TypeName::String,
    ];

    pub fn name(self) -> &'static str {
        match self {
            TypeName::Null => "null",
            TypeName::Boolean => "boolean",
            TypeName::Object => "object",
            TypeName::Array => "array",
            TypeName::Number => "number",
            TypeName::Integer => "integer",
            TypeName::String => "string",
        }
    }

    fn from_name(name: &str) -> Option<TypeName> {
        Self::ALL
            .into_iter()
            .find(|candidate| candidate.name() == name)
    }

    pub fn matches(self, value: &Value) -> bool {
        match self {
            TypeName::Null => value.is_null(),
            TypeName::Boolean => value.is_boolean(),
            TypeName::Object => value.is_object(),
            TypeName::Array => value.is_array(),
            TypeName::Number => value.is_number(),
            TypeName::Integer => is_integer(value),
            TypeName::String => value.is_string(),
        }
    }
}

/// JSON Schema counts `1.0` as an integer, which `serde_json` stores as a float.
fn is_integer(value: &Value) -> bool {
    match value {
        Value::Number(number) => {
            number.is_i64()
                || number.is_u64()
                || number.as_f64().is_some_and(|float| float.fract() == 0.0)
        }
        Value::Null | Value::Bool(_) | Value::String(_) | Value::Array(_) | Value::Object(_) => {
            false
        }
    }
}

/// A regular expression together with the text that the schema wrote, which a refusal prints.
#[derive(Debug)]
pub struct Pattern {
    pub source: String,
    pub regex: Regex,
}

/// A `$ref`, with the document it was written in, because a fragment is relative to that document.
#[derive(Debug)]
pub struct Reference {
    pub resource: usize,
    pub target: String,
}

/// The `if` keyword with the `then` keyword that goes with it.
#[derive(Debug)]
pub struct Conditional {
    pub condition: Schema,
    pub then: Option<Schema>,
}

/// One schema object, with the keywords that this program implements.
#[derive(Debug, Default)]
pub struct Schema {
    pub reference: Option<Reference>,
    pub all_of: Vec<Schema>,
    pub any_of: Vec<Schema>,
    pub not: Option<Box<Schema>>,
    pub conditional: Option<Box<Conditional>>,
    pub type_name: Option<TypeName>,
    pub constant: Option<Value>,
    pub enumeration: Option<Vec<Value>>,
    pub min_length: Option<usize>,
    pub pattern: Option<Pattern>,
    pub format: Option<Format>,
    pub min_items: Option<usize>,
    pub required: Vec<String>,
    pub properties: BTreeMap<String, Schema>,
    pub items: Option<Box<Schema>>,
    pub defs: BTreeMap<String, Schema>,
}

/// A schema that cannot be used, with the place in its document where the problem lies.
#[derive(Debug)]
pub struct SchemaError(String);

impl SchemaError {
    fn new(message: String) -> Self {
        Self(message)
    }
}

impl fmt::Display for SchemaError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// Where the compiler is: the document it reads and the location inside it, for error messages.
struct Context {
    resource: usize,
    at: String,
}

impl Context {
    fn child(&self, segment: &str) -> Context {
        Context {
            resource: self.resource,
            at: format!("{}/{}", self.at, segment),
        }
    }

    fn error(&self, message: &str) -> SchemaError {
        SchemaError::new(format!("{}: {}", self.at, message))
    }
}

impl Schema {
    fn compile(value: &Value, context: &Context) -> Result<Schema, SchemaError> {
        let Some(members) = value.as_object() else {
            return Err(context.error("a schema must be a JSON object"));
        };
        let mut schema = Schema::default();
        for (keyword, argument) in members {
            schema.apply(keyword, argument, &context.child(keyword))?;
        }
        schema.conditional = compile_conditional(members, context)?;
        Ok(schema)
    }

    /// Reads one keyword. A keyword that is not listed is an error, because ignoring it would let a rule go
    /// unchecked without anyone seeing it.
    fn apply(
        &mut self,
        keyword: &str,
        argument: &Value,
        context: &Context,
    ) -> Result<(), SchemaError> {
        match keyword {
            // These carry no rule. `if` and `then` are read together afterwards, and `$id` by the registry.
            "$schema" | "$id" | "title" | "description" | "if" | "then" => {}
            "$defs" => self.defs = compile_named(argument, context)?,
            "$ref" => {
                self.reference = Some(Reference {
                    resource: context.resource,
                    target: text_argument(argument, context)?.to_string(),
                });
            }
            "allOf" => self.all_of = compile_list(argument, context)?,
            "anyOf" => self.any_of = compile_list(argument, context)?,
            "not" => self.not = Some(Box::new(Schema::compile(argument, context)?)),
            "type" => self.type_name = Some(compile_type(argument, context)?),
            "const" => self.constant = Some(argument.clone()),
            "enum" => self.enumeration = Some(compile_enumeration(argument, context)?),
            "minLength" => self.min_length = Some(count_argument(argument, context)?),
            "minItems" => self.min_items = Some(count_argument(argument, context)?),
            "pattern" => self.pattern = Some(compile_pattern(argument, context)?),
            "format" => self.format = Some(compile_format(argument, context)?),
            "required" => self.required = compile_required(argument, context)?,
            "properties" => self.properties = compile_named(argument, context)?,
            "items" => self.items = Some(Box::new(Schema::compile(argument, context)?)),
            other => {
                return Err(context.error(&format!("the keyword {other} is not implemented")));
            }
        }
        Ok(())
    }

    /// Every schema written directly inside this one, not following references.
    pub fn children(&self) -> Vec<&Schema> {
        let mut children: Vec<&Schema> = Vec::new();
        children.extend(self.defs.values());
        children.extend(&self.all_of);
        children.extend(&self.any_of);
        children.extend(self.not.as_deref());
        if let Some(conditional) = &self.conditional {
            children.push(&conditional.condition);
            children.extend(conditional.then.as_ref());
        }
        children.extend(self.properties.values());
        children.extend(self.items.as_deref());
        children
    }
}

fn compile_conditional(
    members: &Map<String, Value>,
    context: &Context,
) -> Result<Option<Box<Conditional>>, SchemaError> {
    match (members.get("if"), members.get("then")) {
        (None, None) => Ok(None),
        (None, Some(_)) => Err(context
            .child("then")
            .error("the keyword then has no meaning without the keyword if")),
        (Some(condition), then) => Ok(Some(Box::new(Conditional {
            condition: Schema::compile(condition, &context.child("if"))?,
            then: then
                .map(|value| Schema::compile(value, &context.child("then")))
                .transpose()?,
        }))),
    }
}

fn text_argument<'a>(argument: &'a Value, context: &Context) -> Result<&'a str, SchemaError> {
    argument
        .as_str()
        .ok_or_else(|| context.error("the argument must be a string"))
}

fn count_argument(argument: &Value, context: &Context) -> Result<usize, SchemaError> {
    argument
        .as_u64()
        .and_then(|count| usize::try_from(count).ok())
        .ok_or_else(|| context.error("the argument must be a non-negative integer"))
}

fn compile_named(
    argument: &Value,
    context: &Context,
) -> Result<BTreeMap<String, Schema>, SchemaError> {
    let Some(members) = argument.as_object() else {
        return Err(context.error("the argument must be an object of schemas"));
    };
    members
        .iter()
        .map(|(name, value)| Ok((name.clone(), Schema::compile(value, &context.child(name))?)))
        .collect()
}

fn compile_list(argument: &Value, context: &Context) -> Result<Vec<Schema>, SchemaError> {
    let Some(entries) = argument.as_array().filter(|entries| !entries.is_empty()) else {
        return Err(context.error("the argument must be a list with at least one schema"));
    };
    entries
        .iter()
        .enumerate()
        .map(|(index, value)| Schema::compile(value, &context.child(&index.to_string())))
        .collect()
}

fn compile_type(argument: &Value, context: &Context) -> Result<TypeName, SchemaError> {
    let name = text_argument(argument, context)?;
    TypeName::from_name(name).ok_or_else(|| context.error(&format!("{name} is not a type name")))
}

fn compile_enumeration(argument: &Value, context: &Context) -> Result<Vec<Value>, SchemaError> {
    match argument.as_array() {
        Some(values) if !values.is_empty() => Ok(values.clone()),
        Some(_) | None => Err(context.error("the argument must be a list with at least one value")),
    }
}

fn compile_pattern(argument: &Value, context: &Context) -> Result<Pattern, SchemaError> {
    let source = text_argument(argument, context)?;
    let regex = Regex::new(source).map_err(|problem| {
        context.error(&format!(
            "the pattern is not a regular expression: {problem}"
        ))
    })?;
    Ok(Pattern {
        source: source.to_string(),
        regex,
    })
}

fn compile_format(argument: &Value, context: &Context) -> Result<Format, SchemaError> {
    let name = text_argument(argument, context)?;
    Format::from_name(name)
        .ok_or_else(|| context.error(&format!("the format {name} is not implemented")))
}

fn compile_required(argument: &Value, context: &Context) -> Result<Vec<String>, SchemaError> {
    let Some(names) = argument.as_array() else {
        return Err(context.error("the argument must be a list of member names"));
    };
    names
        .iter()
        .map(|name| text_argument(name, context).map(str::to_string))
        .collect()
}

/// A resource is one schema document and the identifier that other documents use to refer to it.
#[derive(Debug)]
struct Resource {
    id: String,
    root: Schema,
}

/// All the documents that a schema may refer to.
#[derive(Debug)]
pub struct Registry {
    resources: Vec<Resource>,
}

impl Registry {
    /// Compiles every document and checks that every reference in them leads to a schema.
    pub fn compile(sources: &[&str]) -> Result<Registry, SchemaError> {
        let mut resources: Vec<Resource> = Vec::new();
        for (index, source) in sources.iter().enumerate() {
            let document: Value = serde_json::from_str(source).map_err(|problem| {
                SchemaError::new(format!("schema {index} is not JSON: {problem}"))
            })?;
            let id = document
                .get("$id")
                .and_then(Value::as_str)
                .ok_or_else(|| SchemaError::new(format!("schema {index} has no $id")))?
                .to_string();
            if resources.iter().any(|resource| resource.id == id) {
                return Err(SchemaError::new(format!(
                    "the $id {id} is used by two schemas"
                )));
            }
            let context = Context {
                resource: index,
                at: id.clone(),
            };
            let root = Schema::compile(&document, &context)?;
            resources.push(Resource { id, root });
        }
        let registry = Registry { resources };
        registry.verify_references()?;
        Ok(registry)
    }

    /// The root schema of the document at that position in the list of sources.
    pub fn root(&self, index: usize) -> Option<&Schema> {
        self.resources.get(index).map(|resource| &resource.root)
    }

    /// Finds the schema that a reference names. Only a whole document and a member of its `$defs` can be named,
    /// which are the two forms that the schemas use.
    pub fn resolve(&self, reference: &Reference) -> Option<&Schema> {
        let (document, fragment) = reference
            .target
            .split_once('#')
            .unwrap_or((reference.target.as_str(), ""));
        let resource = if document.is_empty() {
            self.resources.get(reference.resource)?
        } else {
            self.resources
                .iter()
                .find(|resource| resource.id == document)?
        };
        if fragment.is_empty() {
            return Some(&resource.root);
        }
        let name = fragment.strip_prefix("/$defs/")?;
        resource.root.defs.get(name)
    }

    fn verify_references(&self) -> Result<(), SchemaError> {
        for resource in &self.resources {
            let mut pending = vec![&resource.root];
            while let Some(schema) = pending.pop() {
                if let Some(reference) = &schema.reference {
                    if self.resolve(reference).is_none() {
                        return Err(SchemaError::new(format!(
                            "{}: the reference {} leads to no schema",
                            resource.id, reference.target
                        )));
                    }
                }
                pending.extend(schema.children());
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
