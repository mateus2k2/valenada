// Records what the original's validator answers, for the tests of
// crates/backend/src/webserver/validation.rs to replay: ref/validation/fixture.json.
//
// - "requests": requests to every PUT/POST operation of the spec, run through
//   openapi-validator-middleware exactly as WebServer.js sets it up. Bodies are
//   a valid sample of the operation's schema with one or several things broken.
// - "schemas": hand-written schemas that exercise each keyword and their
//   combinations, compiled with AJV the way api-schema-builder compiles a body
//   schema.
//
// Usage: node ref/validation/build-fixture.mjs   (after build-spec.mjs)
import fs from "node:fs";
import {createRequire} from "node:module";
import querystring from "node:querystring";

const VALETUDO = new URL("../../../Valetudo/", import.meta.url);
const OUT = new URL("./fixture.json", import.meta.url);
const require = createRequire(new URL("package.json", VALETUDO));

const Ajv = require("ajv");
const swaggerValidation = require("openapi-validator-middleware");

const spec = JSON.parse(fs.readFileSync(new URL("backend/lib/res/valetudo.openapi.schema.json", VALETUDO), "utf8"));
const {routes} = JSON.parse(fs.readFileSync(new URL("../../crates/backend/res/valetudo.openapi.validation.json", import.meta.url), "utf8"));
swaggerValidation.init(spec);

// The one Express route whose template is not a spec path (see build-spec.mjs).
const CONSUMABLE = "/api/v2/robot/capabilities/ConsumableMonitoringCapability/";
const expressTemplate = route => route.path.startsWith(CONSUMABLE) ?
    `${CONSUMABLE}:type{/:sub_type}` :
    route.path.replace(/{(\w+)}/g, ":$1");

// A small deterministic generator, so that the fixture is reproducible.
let seed = 0x2f6e2b1;
function random(n) {
    seed = (Math.imul(seed, 1103515245) + 12345) >>> 0;
    return (seed >>> 8) % n;
}

/** A value the schema accepts. */
function sample(schema) {
    if (schema.oneOf) {
        return sample(schema.oneOf[0]);
    }
    if (schema.allOf) {
        return Object.assign({}, ...schema.allOf.map(sample));
    }
    if (schema.enum) {
        return schema.enum[0];
    }
    switch (schema.type) {
        case "object":
            return Object.fromEntries(Object.entries(schema.properties ?? {}).map(([k, v]) => [k, sample(v)]));
        case "array":
            return schema.items ? [sample(schema.items), sample(schema.items)] : [];
        case "string":
            return "abc";
        case "number":
        case "integer":
            return schema.minimum ?? schema.maximum ?? 1;
        case "boolean":
            return true;
        default:
            return null;
    }
}

/** Every place in a value: the path to it as a list of keys. */
function places(value, path = []) {
    const out = [path];
    if (Array.isArray(value)) {
        value.forEach((v, i) => out.push(...places(v, [...path, i])));
    } else if (value && typeof value === "object") {
        Object.entries(value).forEach(([k, v]) => out.push(...places(v, [...path, k])));
    }
    return out;
}

const WRONG = [null, true, 1.5, -1, 1000000000, "", "x".repeat(30), [], ["x", 5, {}], {}, {a: 1, 1: 2}];
const DELETE = Symbol("delete");

/** A copy of `value` with the place at `path` replaced (or removed). */
function mutate(value, path, replacement) {
    if (path.length === 0) {
        return replacement === DELETE ? undefined : replacement;
    }
    const copy = Array.isArray(value) ? [...value] : {...value};
    const [key, ...rest] = path;
    if (rest.length === 0 && replacement === DELETE) {
        if (Array.isArray(copy)) {
            copy.splice(key, 1);
        } else {
            delete copy[key];
        }
    } else {
        copy[key] = mutate(copy[key], rest, replacement);
    }
    return copy;
}

function validate(route, queryString, body) {
    const params = Object.fromEntries([...route.path.matchAll(/{(\w+)}/g)].map(m => [m[1], "x"]));
    const error = swaggerValidation._validateRequest({
        path: expressTemplate(route),
        method: route.method.toUpperCase(),
        headers: {"content-type": "application/json"},
        params: params,
        query: querystring.parse(queryString ?? ""),
        body: body,
        files: undefined
    });
    return error ? error.errors : [];
}

const requests = [];
function record(route, queryString, body) {
    const key = JSON.stringify([route.path, queryString, body]);
    if (record.seen.has(key)) {
        return;
    }
    record.seen.add(key);
    requests.push({
        method: route.method.toUpperCase(),
        path: route.path.replace(/{(\w+)}/g, "x"),
        ...(queryString === undefined ? {} : {query: queryString}),
        ...(body === undefined ? {} : {body: body}),
        errors: validate(route, queryString, body)
    });
}
record.seen = new Set();

for (const route of routes) {
    const samples = route.body.oneOf ? route.body.oneOf.map(sample) : [sample(route.body)];
    if (route.body.oneOf) {
        samples.push(Object.assign({}, ...samples)); // may fit several alternatives
    }
    for (const valid of samples) {
        record(route, undefined, valid);
        for (const path of places(valid)) {
            record(route, undefined, mutate(valid, path, DELETE));
            // Every wrong value at the top, a few of them further down.
            const wrong = path.length === 0 ? WRONG : [0, 1, 2].map(() => WRONG[random(WRONG.length)]);
            for (const replacement of wrong) {
                record(route, undefined, mutate(valid, path, replacement));
            }
        }
        // Several things wrong at once, for the order of the errors.
        for (let i = 0; i < 6; i++) {
            let body = Array.isArray(valid) ? [...valid, "unknown"] : {...valid, unknown: 1, 7: "x"};
            for (let j = 0; j < 4; j++) {
                const all = places(body).filter(p => p.length > 0);
                if (all.length === 0) {
                    break;
                }
                const path = all[random(all.length)];
                body = mutate(body, path, random(4) === 0 ? DELETE : WRONG[random(WRONG.length)]);
            }
            record(route, undefined, body);
        }
    }
}
// Query strings; the spec declares no query parameter anywhere.
for (const route of [routes[0], routes.find(r => r.path.endsWith("/{type}")), routes.find(r => r.path.endsWith("/{id}"))]) {
    for (const query of ["", "a=1", "b=2&a=1&b=3", "x&&y=&=z", "10=a&b=1&2=c&01=d", "a%20b=1&c+d=2&%zz=3&%C3%BC=4", "a[b]=1&a[c]=2"]) {
        record(route, query, sample(route.body));
        record(route, query, {unknown: 1});
    }
}

const SCHEMAS = [
    {type: "integer", minimum: 1, maximum: 5},
    {type: "number", minimum: 0.5, maximum: 2.5},
    {minimum: 3},
    {maximum: -1, enum: [-2, "x"]},
    {type: "string", pattern: "^[a-zA-Z0-9 -]{0,24}$"},
    {pattern: "^.{0,3}$"},
    {type: "string", pattern: "b+c?"},
    {pattern: "^a[^b-d]*\\.$"},
    {type: "string", pattern: "^.{2}$", enum: ["ab", "abc"]},
    {type: "array"},
    {type: "array", items: {}},
    {type: "array", items: {type: "integer"}},
    {items: {enum: [1, "a", null, [1], {a: 1}]}},
    {type: "array", items: {type: "array", items: {type: "object", required: ["a"], properties: {a: {type: "number", maximum: 1}}}}},
    {type: "object"},
    {type: "object", required: []},
    {required: ["a"]},
    {type: "object", required: ["a", "b", "c"], properties: {b: {type: "string"}, c: {}, d: {type: "number"}}, additionalProperties: false},
    {type: "object", additionalProperties: {type: "number"}},
    {type: "object", properties: {a: {}}, additionalProperties: {type: "string", enum: ["x"]}},
    {additionalProperties: false},
    {type: "object", additionalProperties: true, properties: {}},
    {type: "object", additionalProperties: {}, required: ["z"]},
    {type: "object", required: ["a-b"], properties: {"a-b": {type: "string"}, "it's": {type: "number"}, "a/b~c": {type: "boolean"}, "ü x": {type: "null"}, 1: {type: "string"}, $_a1: {type: "string"}}},
    {type: "object", properties: {b: {type: "string"}, 1: {type: "string"}, a: {type: "string"}, 0: {type: "string"}}, required: ["a", "0", "b", "1"]},
    {oneOf: [{type: "string"}, {type: "number"}]},
    {oneOf: [{type: "integer"}, {type: "number"}, {minimum: 0}]},
    {oneOf: [{}, {type: "string"}]},
    {type: "object", oneOf: [{required: ["a"]}, {required: ["b"]}], properties: {a: {type: "string"}}},
    {oneOf: [{type: "object", properties: {a: {type: "string", enum: ["x"]}}}, {type: "object", properties: {a: {type: "string", enum: ["y"]}, b: {type: "number"}}}]},
    {allOf: [{type: "object", properties: {a: {type: "string"}}}, {}, {required: ["b"]}], enum: [{a: "x", b: 1}]},
    {allOf: [{oneOf: [{type: "string"}, {type: "array", items: {type: "string"}}]}, {enum: ["x", ["x"], 1]}]},
    {type: "boolean", enum: [true]},
    {type: "null"},
    {enum: [1, 2.5, "1", false]},
    {type: "number", enum: [1, 2]},
    {}
];
const DATA = [
    undefined, null, true, false, 0, 1, -1, -2, 2.5, 3, 6, 1e21, "", "x", "y", "1", "ab", "abc", "bc", "xbbcc", "a.", "ax.", "ac.", "aaaa",
    "é", "\u{1F600}\u{1F600}", "a\nb", "Some Name-1", "under_score", "x".repeat(25),
    [], [1], [1, "a", null], [1.5], [[1]], [{a: 1}], [[{a: 1}, {a: 2}, {}], [], [5]], ["x"], ["x", 1],
    {}, {a: 1}, {a: "x"}, {a: "y"}, {a: "y", b: 1}, {b: 1}, {a: "x", b: 1}, {b: 1, a: "x"}, {z: 1}, {z: "x", y: "y"},
    {a: 1, b: "s", c: null, d: "no", e: 1, 1: 2, 0: 3},
    {"a-b": 1, "it's": "s", "a/b~c": 1, "ü x": 1, 1: 1, $_a1: 1},
    {"a-b": "s", "it's": 1, "a/b~c": true, "ü x": null, 1: "s", $_a1: "s"},
    {x: "x", "y z": "y", "q'r": 5}
];
const schemas = SCHEMAS.map(schema => {
    const compiled = new Ajv({allErrors: true, nullable: true}).compile(schema);
    return {
        schema: schema,
        cases: DATA.map(data => {
            compiled(data);
            return {...(data === undefined ? {} : {data: data}), errors: compiled.errors ?? []};
        })
    };
});

fs.writeFileSync(OUT, JSON.stringify({requests, schemas}) + "\n");
const invalid = requests.filter(r => r.errors.length).length;
console.log(`${requests.length} requests (${invalid} invalid), ${schemas.length} schemas x ${DATA.length} values, ${fs.statSync(OUT).size} bytes`);
