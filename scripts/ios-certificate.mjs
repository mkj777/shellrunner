// Checks the fixed Apple Development certificate before Xcode sees it, and afterwards that the account
// did not get another one:
//   node scripts/ios-certificate.mjs check <certificate.pem>
//   node scripts/ios-certificate.mjs after
// Both ask App Store Connect with KEY (the .p8), KEY_ID and ISSUER.
import { createSign, X509Certificate } from "node:crypto";
import { appendFileSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { tmpdir } from "node:os";
import { pathToFileURL } from "node:url";

export const warnDays = 60;
const team = "SKUY24F7D3";
const development = new Set(["DEVELOPMENT", "IOS_DEVELOPMENT"]);
const renew = "see \"Signing\" under \"The iPhone app\" in docs/architecture.md";

const serialOf = (hex) => hex.toUpperCase().replace(/^0+/, "");

export function developmentCertificates(listed) {
  return listed
    .filter((c) => development.has(c.attributes.certificateType))
    .map((c) => ({ id: c.id, serial: serialOf(c.attributes.serialNumber), name: c.attributes.displayName ?? c.attributes.name ?? c.id }));
}

export function judge({ certificate, listed, now = Date.now() }) {
  const { subject, serialNumber, validTo } = certificate;
  const field = (name) => subject.split("\n").find((line) => line.startsWith(`${name}=`))?.slice(name.length + 1) ?? "";
  const name = field("CN");
  const day = new Date(validTo).toISOString().slice(0, 10);
  const days = Math.floor((Date.parse(validTo) - now) / 86_400_000);
  const fail = (error) => ({ error });
  if (!name.startsWith("Apple Development:") && !name.startsWith("iPhone Developer:")) {
    return fail(`IOS_CERTIFICATE holds "${name}", not an "Apple Development" certificate; ${renew}.`);
  }
  if (field("OU") !== team) return fail(`IOS_CERTIFICATE belongs to team ${field("OU")}, not to ${team}; ${renew}.`);
  if (Date.parse(validTo) <= now) return fail(`The certificate in IOS_CERTIFICATE expired on ${day}; ${renew}.`);
  if (!developmentCertificates(listed).some((c) => c.serial === serialOf(serialNumber))) {
    return fail(`The certificate in IOS_CERTIFICATE (serial ${serialNumber}) is revoked or not part of this account; ${renew}.`);
  }
  const until = `valid until ${day}, ${days} days left`;
  return {
    summary: `Signing certificate: ${name}, ${until}`,
    warning: days <= warnDays ? `The iOS signing certificate is ${until}. Renew it now; ${renew}.` : undefined,
  };
}

export const added = (before, after) => after.filter((c) => !before.some((b) => b.id === c.id));

const base64url = (value) => Buffer.from(value).toString("base64url");

export function token({ key, keyId, issuer, now = Date.now() }) {
  const at = Math.floor(now / 1000);
  const head = base64url(JSON.stringify({ alg: "ES256", kid: keyId, typ: "JWT" }));
  const body = base64url(JSON.stringify({ iss: issuer, iat: at, exp: at + 600, aud: "appstoreconnect-v1" }));
  const signature = createSign("SHA256").update(`${head}.${body}`).sign({ key, dsaEncoding: "ieee-p1363" });
  return `${head}.${body}.${signature.toString("base64url")}`;
}

async function certificates() {
  const { KEY: key, KEY_ID: keyId, ISSUER: issuer } = process.env;
  const response = await fetch("https://api.appstoreconnect.apple.com/v1/certificates?limit=200", {
    headers: { Authorization: `Bearer ${token({ key, keyId, issuer })}` },
  });
  if (!response.ok) throw new Error(`App Store Connect answered ${response.status}: ${(await response.text()).slice(0, 500)}`);
  return (await response.json()).data;
}

function say(level, line) {
  console.log(level ? `::${level}::${line}` : line);
  if (process.env.GITHUB_STEP_SUMMARY) appendFileSync(process.env.GITHUB_STEP_SUMMARY, `${level === "warning" ? "⚠️ " : ""}${line}\n\n`);
}

async function main([command, pem]) {
  const file = join(process.env.RUNNER_TEMP ?? tmpdir(), "ios-certificates.json");
  if (command === "check") {
    const listed = await certificates();
    const result = judge({ certificate: new X509Certificate(readFileSync(pem)), listed });
    if (result.error) {
      say("error", result.error);
      return 1;
    }
    say(undefined, result.summary);
    if (result.warning) say("warning", result.warning);
    writeFileSync(file, JSON.stringify(developmentCertificates(listed)));
    return 0;
  }
  if (command === "after") {
    const before = JSON.parse(readFileSync(file, "utf8"));
    const after = developmentCertificates(await certificates());
    const more = added(before, after);
    if (more.length) {
      say("error", `This run added a development certificate to the account: ${more.map((c) => c.name).join(", ")}. Xcode did not use the fixed one.`);
      return 1;
    }
    say(undefined, `Development certificates in the account: ${before.length} before, ${after.length} after, none new`);
    return 0;
  }
  console.error("usage: node scripts/ios-certificate.mjs check <certificate.pem> | after");
  return 2;
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
  main(process.argv.slice(2)).then(
    (code) => (process.exitCode = code),
    (error) => {
      say("error", `The signing certificate could not be checked: ${error.message}`);
      process.exitCode = 1;
    },
  );
}
