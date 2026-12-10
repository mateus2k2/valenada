// Reduces the original's OpenAPI spec to what request validation needs and
// writes it to crates/backend/res/valetudo.openapi.validation.json, which the
// Rust port embeds (webserver/validation.rs).
//
// It does at build time what api-schema-builder does when the original starts:
// dereference every `$ref`, apply its OpenAPI 3 readOnly handling, and keep for
// every PUT/POST operation the schema AJV would compile. Annotations AJV does
// not validate (description, example, ...) are dropped. Anything the Rust
// validator does not implement makes this script fail instead of being
// silently ignored.
//
// Usage: node ref/validation/build-spec.mjs   (after `npm ci && npm run build_openapi_schema` in ../Valetudo)
import fs from "node:fs";
import {createRequire} from "node:module";

const VALETUDO = new URL("../../../Valetudo/", import.meta.url);
const OUT = new URL("../../crates/backend/res/valetudo.openapi.validation.json", import.meta.url);
const require = createRequire(new URL("package.json", VALETUDO));

const Ajv = require("ajv");
const deref = require("json-schema-deref-sync");
const schemaUtils = require("api-schema-builder/src/utils/schemaUtils");
const {validationTypes} = require("api-schema-builder/src/utils/common");

/** Keywords webserver/validation.rs implements. */
const SUPPORTED = ["type", "enum", "required", "properties", "additionalProperties", "items", "minimum", "maximum", "pattern", "allOf", "oneOf"];
/** JSON types validation.rs knows. */
const TYPES = ["object", "array", "string", "number", "integer", "boolean", "null"];
/** Everything the original's AJV instance treats as a validation keyword. */
const AJV_RULES = new Ajv({allErrors: true, nullable: true}).RULES.all;

/**
 * Express routes whose template is not a path of the spec. The original's
 * validator looks the route template up in the spec (same number of segments,
 * `:param` segments match anything), so both request shapes of such a route
 * are validated against the spec path named here.
 */
const EXPRESS_ROUTES = [
    {
        template: "/api/v2/robot/capabilities/ConsumableMonitoringCapability/:type{/:sub_type}",
        specPath: "/api/v2/robot/capabilities/ConsumableMonitoringCapability/{type}/{sub_type}",
        requestPaths: [
            "/api/v2/robot/capabilities/ConsumableMonitoringCapability/{type}",
            "/api/v2/robot/capabilities/ConsumableMonitoringCapability/{type}/{sub_type}"
        ]
    }
];

function fail(where, what) {
    throw new Error(`${where}: ${what}`);
}

/** Keeps the validation keywords of a dereferenced schema; fails on unsupported ones. */
function reduce(schema, where) {
    if (schema === null || typeof schema !== "object" || Array.isArray(schema)) {
        fail(where, "schema is not an object");
    }
    const out = {};
    for (const [key, value] of Object.entries(schema)) {
        if (!AJV_RULES[key]) {
            continue; // an annotation
        }
        if (!SUPPORTED.includes(key)) {
            fail(where, `unsupported keyword "${key}"`);
        }
        const at = `${where}/${key}`;
        switch (key) {
            case "type":
                if (!TYPES.includes(value)) {
                    fail(at, `unsupported type ${JSON.stringify(value)}`);
                }
                out.type = value;
                break;
            case "required":
                if (!Array.isArray(value) || value.some(e => typeof e !== "string")) {
                    fail(at, "not an array of strings");
                }
                out.required = value;
                break;
            case "enum":
                if (!Array.isArray(value)) {
                    fail(at, "not an array");
                }
                out.enum = value;
                break;
            case "minimum":
            case "maximum":
                if (typeof value !== "number") {
                    fail(at, "not a number");
                }
                out[key] = value;
                break;
            case "pattern":
                if (typeof value !== "string") {
                    fail(at, "not a string");
                }
                out.pattern = value;
                break;
            case "properties":
                out.properties = Object.fromEntries(Object.entries(value).map(([name, sub]) => {
                    if (name === "__proto__") {
                        fail(at, "__proto__ property");
                    }
                    return [name, reduce(sub, `${at}/${name}`)];
                }));
                break;
            case "additionalProperties":
                out.additionalProperties = typeof value === "boolean" ? value : reduce(value, at);
                break;
            case "items":
                out.items = reduce(value, at); // fails on the array form
                break;
            case "allOf":
            case "oneOf":
                if (!Array.isArray(value)) {
                    fail(at, "not an array");
                }
                out[key] = value.map((sub, i) => reduce(sub, `${at}/${i}`));
                break;
        }
    }
    return out;
}

const spec = JSON.parse(fs.readFileSync(new URL("backend/lib/res/valetudo.openapi.schema.json", VALETUDO), "utf8"));
const dereferenced = deref(spec, {failOnMissing: true});
if (dereferenced instanceof Error) {
    throw dereferenced;
}
if (dereferenced.servers?.length || dereferenced.basePath) {
    fail("spec", "base paths are not supported");
}

/** What the original validates for one operation of the spec. */
function operation(specPath, method) {
    const where = `${method.toUpperCase()} ${specPath}`;
    const pathItem = dereferenced.paths[specPath];
    const op = pathItem[method];

    // buildPathParameters + buildParametersValidation
    const params = [];
    const required = [];
    for (const parameter of [].concat(op.parameters ?? [], pathItem.parameters ?? [])) {
        if (parameter.in !== "path") {
            fail(where, `unsupported "${parameter.in}" parameter "${parameter.name}"`);
        }
        const {name, in: _in, required: isRequired, schema, ...rest} = parameter;
        const merged = reduce({...rest, ...schema}, `${where} parameter ${name}`);
        // Path values are strings, so a string parameter can never fail.
        if (JSON.stringify(merged) !== '{"type":"string"}') {
            fail(where, `parameter "${name}" is not a plain string`);
        }
        if (!params.includes(name)) {
            params.push(name);
        }
        if (isRequired && !required.includes(name)) {
            required.push(name);
        }
    }

    // buildRequestBodyValidation: one validator per content type, the
    // application/json one being the fallback for every other type.
    const content = op.requestBody?.content;
    if (!content || Object.keys(content).join() !== "application/json" || !content["application/json"].schema) {
        fail(where, "expected exactly one application/json request body schema");
    }
    const bodySchema = content["application/json"].schema;
    if (bodySchema.discriminator) {
        fail(where, "discriminator is not supported");
    }
    const body = reduce(schemaUtils.addOAI3Support(bodySchema, validationTypes.request), `${where} body`);

    return {params, required, body};
}

const routes = [];
for (const [specPath, pathItem] of Object.entries(dereferenced.paths)) {
    for (const method of Object.keys(pathItem)) {
        if (method !== "put" && method !== "post") {
            continue; // only PUT and POST handlers use the validator
        }
        const override = EXPRESS_ROUTES.find(r => r.requestPaths.includes(specPath));
        if (override) {
            if (override.done) {
                continue;
            }
            override.done = true;
            for (const requestPath of override.requestPaths) {
                routes.push({path: requestPath, method, ...operation(override.specPath, method)});
            }
        } else {
            routes.push({path: specPath, method, ...operation(specPath, method)});
        }
    }
}

// The port matches the request path against these templates, the original the
// Express route template; that is only the same if no two templates overlap.
const segments = route => route.path.split("/");
for (const a of routes) {
    for (const b of routes) {
        if (a !== b && a.method === b.method && segments(a).length === segments(b).length &&
            segments(a).every((seg, i) => seg.startsWith("{") || segments(b)[i].startsWith("{") || seg === segments(b)[i])) {
            fail(a.path, `overlaps ${b.path}`);
        }
    }
}

fs.writeFileSync(OUT, JSON.stringify({routes}) + "\n");
console.log(`${routes.length} routes, ${fs.statSync(OUT).size} bytes -> ${OUT.pathname}`);
