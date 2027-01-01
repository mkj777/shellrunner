import assert from "node:assert/strict";
import { createVerify, generateKeyPairSync } from "node:crypto";
import { test } from "node:test";
import { added, developmentCertificates, judge, token } from "./ios-certificate.mjs";

const now = Date.parse("2026-12-27T12:00:00Z");
const certificate = (over = {}) => ({
  subject: "UID=1\nCN=Apple Development: A Person (X1)\nOU=SKUY24F7D3\nO=A Person\nC=DE",
  serialNumber: "0A1B",
  validTo: "Dec 27 12:00:00 2027 GMT",
  ...over,
});
const entry = (id, serialNumber, certificateType = "DEVELOPMENT") => ({ id, attributes: { certificateType, serialNumber, displayName: id } });
const listed = [entry("one", "a1b"), entry("other", "FF", "DISTRIBUTION")];

test("a valid certificate of the account passes and says until when", () => {
  const result = judge({ certificate: certificate(), listed, now });
  assert.equal(result.error, undefined);
  assert.equal(result.warning, undefined);
  assert.match(result.summary, /until 2027-12-27, 365 days left/);
});

test("warns from 60 days before the certificate expires", () => {
  const near = (validTo) => judge({ certificate: certificate({ validTo }), listed, now }).warning;
  assert.equal(near("Feb 26 12:00:00 2027 GMT"), undefined);
  assert.match(near("Feb 25 12:00:00 2027 GMT"), /60 days left\. Renew it now/);
});

test("stops at an expired, revoked, foreign or wrong kind of certificate", () => {
  const error = (over, list = listed) => judge({ certificate: certificate(over), listed: list, now }).error;
  assert.match(error({ validTo: "Dec 26 12:00:00 2026 GMT" }), /expired on 2026-12-26/);
  assert.match(error({}, [entry("two", "22")]), /revoked or not part of this account/);
  assert.match(error({}, [entry("one", "0A1B", "DISTRIBUTION")]), /revoked or not part/);
  assert.match(error({ subject: "CN=Apple Distribution: A\nOU=SKUY24F7D3" }), /not an "Apple Development" certificate/);
  assert.match(error({ subject: "CN=Apple Development: A\nOU=OTHER" }), /team OTHER/);
});

test("notices a certificate the run added", () => {
  const before = developmentCertificates(listed);
  assert.deepEqual(added(before, before), []);
  const after = developmentCertificates([...listed, entry("new", "33", "IOS_DEVELOPMENT")]);
  assert.deepEqual(added(before, after).map((c) => c.name), ["new"]);
});

test("signs a token App Store Connect can verify", () => {
  const { privateKey, publicKey } = generateKeyPairSync("ec", { namedCurve: "P-256" });
  const key = privateKey.export({ type: "pkcs8", format: "pem" });
  const [head, body, signature] = token({ key, keyId: "KID", issuer: "ISS", now }).split(".");
  assert.deepEqual(JSON.parse(Buffer.from(head, "base64url")), { alg: "ES256", kid: "KID", typ: "JWT" });
  assert.equal(JSON.parse(Buffer.from(body, "base64url")).aud, "appstoreconnect-v1");
  const verify = createVerify("SHA256").update(`${head}.${body}`);
  assert.ok(verify.verify({ key: publicKey, dsaEncoding: "ieee-p1363" }, Buffer.from(signature, "base64url")));
});
