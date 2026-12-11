// Writes ref/requests-validation.json: requests with bodies the original
// rejects (or barely accepts), for every PUT/POST operation of the spec, to
// run through ref/compare.mjs:
//
//   ORIGINAL=http://127.0.0.1:18080 PORT=http://127.0.0.1:18081 node ref/compare.mjs ref/requests-validation.json
//
// Bodies that would pass validation and change the robot or the configuration
// are left out; what is sent is invalid, apart from the empty bodies (`{}` and
// a zero-length one), which some schemas accept and the handlers then refuse.
//
// Usage: node ref/validation/build-requests.mjs   (after build-spec.mjs)
import fs from "node:fs";
import {createRequire} from "node:module";

const VALETUDO = new URL("../../../Valetudo/", import.meta.url);
const OUT = new URL("../requests-validation.json", import.meta.url);
const require = createRequire(new URL("package.json", VALETUDO));
const swaggerValidation = require("openapi-validator-middleware");

const spec = JSON.parse(fs.readFileSync(new URL("backend/lib/res/valetudo.openapi.schema.json", VALETUDO), "utf8"));
const {routes} = JSON.parse(fs.readFileSync(new URL("../../crates/backend/res/valetudo.openapi.validation.json", import.meta.url), "utf8"));
swaggerValidation.init(spec);

/** Operations whose handler does something lasting even with an empty object. */
const NO_EMPTY_OBJECT = [
    "/api/v2/updater/config",
    "/api/v2/valetudo/config/customizations",
    "/api/v2/robot/capabilities/DoNotDisturbCapability",
    "/api/v2/robot/capabilities/WifiConfigurationCapability",
    "/api/v2/robot/capabilities/CombinedVirtualRestrictionsCapability",
    "/api/v2/robot/capabilities/MapAnnotationsCapability"
];

const CONSUMABLE = "/api/v2/robot/capabilities/ConsumableMonitoringCapability/";
function isInvalid(route, body) {
    return swaggerValidation._validateRequest({
        path: route.path.startsWith(CONSUMABLE) ? `${CONSUMABLE}:type{/:sub_type}` : route.path.replace(/{(\w+)}/g, ":$1"),
        method: route.method.toUpperCase(),
        headers: {"content-type": "application/json"},
        params: Object.fromEntries([...route.path.matchAll(/{(\w+)}/g)].map(m => [m[1], "x"])),
        query: {},
        body: body,
        files: undefined
    }) !== undefined;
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
            return schema.items ? [sample(schema.items)] : [];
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

/** Copies of `value` with one place each replaced by something else, depth first. */
function* broken(value) {
    for (const replacement of [null, 5.5, "nope", true, [], {}, [{}], {unknown: 1}]) {
        if (JSON.stringify(replacement) !== JSON.stringify(value)) {
            yield replacement;
        }
    }
    if (Array.isArray(value)) {
        for (let i = 0; i < value.length; i++) {
            for (const element of broken(value[i])) {
                yield value.map((v, j) => j === i ? element : v);
            }
        }
        yield [...value, "unknown"];
    } else if (value && typeof value === "object") {
        for (const key of Object.keys(value)) {
            const {[key]: _removed, ...rest} = value;
            yield rest;
            for (const property of broken(value[key])) {
                yield {...value, [key]: property};
            }
        }
        yield {...value, unknown: 1};
    }
}

/**
 * The capabilities of the original's MockValetudoRobot. Routes of any other
 * capability do not exist there; both servers answer 404, each with a page of
 * its own, so only status and content type are compared for them.
 */
const MOCK_CAPABILITIES = [
    "BasicControlCapability", "CarpetModeControlCapability", "ConsumableMonitoringCapability", "DoNotDisturbCapability",
    "FanSpeedControlCapability", "WaterUsageControlCapability", "SpeakerVolumeControlCapability", "SpeakerTestCapability",
    "KeyLockCapability", "ObstacleAvoidanceControlCapability", "LocateCapability", "WifiConfigurationCapability",
    "WifiScanCapability", "GoToLocationCapability", "MapResetCapability", "PersistentMapControlCapability",
    "PendingMapChangeHandlingCapability", "MapSegmentationCapability", "ZoneCleaningCapability",
    "AutoEmptyDockManualTriggerCapability", "AutoEmptyDockAutoEmptyIntervalControlCapability", "MappingPassCapability",
    "VoicePackManagementCapability", "ManualControlCapability", "CurrentStatisticsCapability", "TotalStatisticsCapability",
    "OperationModeControlCapability", "PetObstacleAvoidanceControlCapability",
    "CollisionAvoidantNavigationControlCapability", "CarpetSensorModeControlCapability",
    "MopDockCleanManualTriggerCapability", "MopDockDryManualTriggerCapability"
];

const requests = [];
for (const route of routes) {
    const path = route.path.replace(/{(\w+)}/g, (_, name) => name === "id" ? "00000000-0000-0000-0000-000000000000" : name === "type" ? "brush" : "main");
    const method = route.method.toUpperCase();
    const capability = /\/api\/v2\/robot\/capabilities\/([A-Za-z]+)/.exec(route.path)?.[1];
    const missing = capability !== undefined && !MOCK_CAPABILITIES.includes(capability);
    const add = body => requests.push({path: path, method: method, ...(body === undefined ? {} : {body: body}), ...(missing ? {ignoreBody: true} : {})});

    add(undefined);
    add("{nope");
    add("null");
    add("  ");
    if (!NO_EMPTY_OBJECT.includes(route.path) || isInvalid(route, {})) {
        add(""); // a zero-length JSON body is `{}` to the body parser
        add({});
    }
    const seen = new Set(["{}"]);
    let count = 0;
    for (const body of broken(sample(route.body))) {
        const key = JSON.stringify(body);
        if (count < 24 && !seen.has(key) && typeof body === "object" && body !== null && isInvalid(route, body)) {
            count++;
            seen.add(key);
            add(body);
        }
    }
}

// Parameters: a query string is never declared, and the consumable route
// needs its second path parameter.
const basic = "/api/v2/robot/capabilities/BasicControlCapability";
requests.push({path: `${basic}?foo=1&bar=2&foo=3`, method: "PUT", body: {action: "fly"}});
requests.push({path: `${basic}?b=1&10=x&9&a%20b=2`, method: "PUT", body: {action: "stop", extra: 1}});
requests.push({path: `${basic}?`, method: "PUT", body: {action: "fly"}});
requests.push({path: "/api/v2/valetudo/log/level?x", method: "PUT", body: {level: "loud"}});
requests.push({path: "/api/v2/robot/capabilities/ConsumableMonitoringCapability/brush", method: "PUT", body: {action: "reset"}});
requests.push({path: "/api/v2/robot/capabilities/ConsumableMonitoringCapability/brush?a=1", method: "PUT", body: {action: "nope"}});
// Bodies the JSON parser refuses are a 500 wherever they are sent.
requests.push({path: "/api/v2/robot/capabilities/NoSuchCapability", method: "PUT", body: "[1,]"});
requests.push({path: "/api/v2/robot/state/attributes", method: "POST", body: "{nope"});
requests.push({path: "/api/v2/robot/capabilities/BasicControlCapability", method: "POST", body: "5"});

fs.writeFileSync(OUT, "[\n" + requests.map(r => "  " + JSON.stringify(r)).join(",\n") + "\n]\n");
console.log(`${requests.length} requests -> ${OUT.pathname}`);
