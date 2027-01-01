import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";

const API_BASE = "https://api.appstoreconnect.apple.com";

const DEFAULT_WHATS_NEW_ZH =
  "新增远程电台控制面板（支持 NRL Type=12 串口透传、Icom CI-V 全系及 Yaesu 网关、5×7 点阵仿真皮肤与离线演示），优化 VFO 飞轮调谐节流与 CI-V 频率指令合并。";
const DEFAULT_WHATS_NEW_EN =
  "Added remote rig control panel (NRL Type=12 serial passthrough, Icom CI-V & Yaesu gateway, 5x7 dot-matrix faceplate skin & offline demo), plus VFO flywheel tuning throttle and CI-V frequency command coalescing.";

const SUBMITTED_STATES = new Set([
  "WAITING_FOR_REVIEW",
  "IN_REVIEW",
  "PENDING_DEVELOPER_RELEASE",
]);

const EDITABLE_STATES = new Set([
  "PREPARE_FOR_SUBMISSION",
  "DEVELOPER_REJECTED",
  "REJECTED",
  "METADATA_REJECTED",
  "INVALID_BINARY",
]);

function readJson(relPath) {
  return JSON.parse(fs.readFileSync(path.resolve(process.cwd(), relPath), "utf8"));
}

function base64Url(input) {
  const buf = Buffer.isBuffer(input) ? input : Buffer.from(input, "utf8");
  return buf.toString("base64url");
}

function createAscJwt(keyId, issuerId, privateKeyPem) {
  const now = Math.floor(Date.now() / 1000);
  const header = { alg: "ES256", kid: keyId, typ: "JWT" };
  const payload = {
    iss: issuerId,
    iat: now,
    exp: now + 600,
    aud: "appstoreconnect-v1",
  };
  const signingInput = `${base64Url(JSON.stringify(header))}.${base64Url(JSON.stringify(payload))}`;
  const signature = crypto.sign("sha256", Buffer.from(signingInput, "utf8"), {
    key: privateKeyPem,
    dsaEncoding: "ieee-p1363",
  });
  return `${signingInput}.${base64Url(signature)}`;
}

function sleep(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

function formatAscErrors(status, text) {
  try {
    const parsed = JSON.parse(text);
    if (Array.isArray(parsed?.errors) && parsed.errors.length > 0) {
      const details = parsed.errors
        .map((e) => {
          const code = e.code || "UNKNOWN";
          const title = e.title || "";
          const detail = e.detail || "";
          const pointer = e.source?.pointer ? ` (source: ${e.source.pointer})` : "";
          return `[${code}] ${title}${detail ? `: ${detail}` : ""}${pointer}`;
        })
        .join("\n  ");
      return `HTTP ${status}\n  ${details}`;
    }
  } catch {
    // fall through to raw body
  }
  return `HTTP ${status}: ${text.slice(0, 1000)}`;
}

async function main() {
  const keyId = process.env.ASC_API_KEY_ID?.trim();
  const issuerId = process.env.ASC_API_ISSUER_ID?.trim();
  const p8Base64 = process.env.ASC_API_KEY_P8_BASE64?.replace(/\s+/g, "");

  if (!keyId || !issuerId || !p8Base64) {
    throw new Error("Missing required ASC_API_KEY_ID / ASC_API_ISSUER_ID / ASC_API_KEY_P8_BASE64");
  }

  const pkgJson = readJson("package.json");
  const masConf = readJson("src-tauri/tauri.mas.json");

  const appId = process.env.ASC_APP_ID?.trim() || "6758810758";
  const targetVersion = process.env.TARGET_VERSION?.trim() || String(pkgJson.version);
  const targetBuild =
    process.env.TARGET_BUILD_NUMBER?.trim() || String(masConf.bundle?.macOS?.bundleVersion ?? "");
  const whatsNewZh = process.env.WHATS_NEW_ZH?.trim() || DEFAULT_WHATS_NEW_ZH;
  const whatsNewEn = process.env.WHATS_NEW_EN?.trim() || DEFAULT_WHATS_NEW_EN;
  const dryRun = String(process.env.DRY_RUN || "").toLowerCase() === "true";

  if (!targetVersion || !targetBuild) {
    throw new Error(`Invalid target version/build: version=${targetVersion}, build=${targetBuild}`);
  }

  console.log(`Target: appId=${appId}, platform=MAC_OS, version=${targetVersion}, build=${targetBuild}, dryRun=${dryRun}`);

  const privateKeyPem = Buffer.from(p8Base64, "base64").toString("utf8");
  const token = createAscJwt(keyId, issuerId, privateKeyPem);

  async function ascRequest(method, apiPath, body) {
    const res = await fetch(`${API_BASE}${apiPath}`, {
      method,
      headers: {
        Authorization: `Bearer ${token}`,
        Accept: "application/json",
        ...(body !== undefined ? { "Content-Type": "application/json" } : {}),
      },
      body: body !== undefined ? JSON.stringify(body) : undefined,
    });
    const text = await res.text();
    if (!res.ok) {
      const err = new Error(`${method} ${apiPath} failed: ${formatAscErrors(res.status, text)}`);
      err.status = res.status;
      err.rawBody = text;
      throw err;
    }
    return text ? JSON.parse(text) : null;
  }

  // Step A: Find the macOS build
  console.log("\n==> Step A: Looking up macOS build...");
  let matchedBuild = null;
  for (let attempt = 1; attempt <= 6; attempt++) {
    const buildsResp = await ascRequest(
      "GET",
      `/v1/builds?filter[app]=${encodeURIComponent(appId)}&filter[version]=${encodeURIComponent(targetBuild)}&include=preReleaseVersion&limit=20`,
    );
    const includedMap = new Map();
    for (const inc of buildsResp?.included || []) {
      includedMap.set(`${inc.type}:${inc.id}`, inc);
    }
    const candidates = (buildsResp?.data || []).map((b) => {
      const prvRef = b.relationships?.preReleaseVersion?.data;
      const prv = prvRef ? includedMap.get(`${prvRef.type}:${prvRef.id}`) : null;
      return {
        id: b.id,
        buildNumber: b.attributes?.version,
        processingState: b.attributes?.processingState,
        uploadedDate: b.attributes?.uploadedDate,
        platform: prv?.attributes?.platform,
        marketingVersion: prv?.attributes?.version,
      };
    });
    console.log(
      `  Attempt ${attempt}: found ${candidates.length} build(s):`,
      JSON.stringify(candidates),
    );
    matchedBuild = candidates.find(
      (c) => c.platform === "MAC_OS" && c.marketingVersion === targetVersion,
    );
    if (!matchedBuild) {
      if (attempt < 6) {
        console.log("  Build not visible yet, retrying in 15s...");
        await sleep(15_000);
        continue;
      }
      throw new Error(`No MAC_OS build found for version=${targetVersion} build=${targetBuild}`);
    }
    if (matchedBuild.processingState === "VALID") {
      break;
    }
    if (matchedBuild.processingState === "PROCESSING" && attempt < 6) {
      console.log("  Build is still PROCESSING, waiting 15s...");
      await sleep(15_000);
      continue;
    }
    throw new Error(
      `Matched build ${matchedBuild.id} is not VALID (processingState=${matchedBuild.processingState})`,
    );
  }
  console.log(`  Selected VALID build: id=${matchedBuild.id} (${matchedBuild.marketingVersion} / ${matchedBuild.buildNumber})`);

  // Step B: Find, reuse, or create MAC_OS appStoreVersion
  console.log("\n==> Step B: Checking MAC_OS appStoreVersions...");
  const versionsResp = await ascRequest(
    "GET",
    `/v1/apps/${encodeURIComponent(appId)}/appStoreVersions?filter[platform]=MAC_OS&limit=10`,
  );
  const versions = versionsResp?.data || [];
  for (const v of versions) {
    console.log(`  - id=${v.id} version=${v.attributes?.versionString} state=${v.attributes?.appStoreState}`);
  }

  const alreadySubmitted = versions.find(
    (v) =>
      v.attributes?.versionString === targetVersion &&
      SUBMITTED_STATES.has(v.attributes?.appStoreState),
  );
  if (alreadySubmitted) {
    console.log(
      `\nVersion ${targetVersion} is already submitted (id=${alreadySubmitted.id}, state=${alreadySubmitted.attributes?.appStoreState}). Nothing to do.`,
    );
    return;
  }

  let targetVer = versions.find((v) => EDITABLE_STATES.has(v.attributes?.appStoreState)) || null;
  if (dryRun) {
    console.log("\nDRY_RUN=true — stopping before any mutating API calls.");
    console.log(`  Would reuse editable version: ${targetVer ? `${targetVer.id} (${targetVer.attributes?.versionString}, ${targetVer.attributes?.appStoreState})` : "none (would create new)"}`);
    const subsResp = await ascRequest(
      "GET",
      `/v1/apps/${encodeURIComponent(appId)}/reviewSubmissions?filter[platform]=MAC_OS&filter[state]=READY_FOR_REVIEW,UNRESOLVED_ISSUES&limit=10`,
    );
    console.log(`  Existing draft reviewSubmissions: ${JSON.stringify((subsResp?.data || []).map((s) => ({ id: s.id, state: s.attributes?.state })))}`);
    return;
  }

  if (targetVer) {
    console.log(`  Reusing editable version id=${targetVer.id} (state=${targetVer.attributes?.appStoreState})`);
    if (targetVer.attributes?.versionString !== targetVersion) {
      console.log(`  Updating versionString ${targetVer.attributes?.versionString} -> ${targetVersion}...`);
      const patched = await ascRequest("PATCH", `/v1/appStoreVersions/${encodeURIComponent(targetVer.id)}`, {
        data: {
          type: "appStoreVersions",
          id: targetVer.id,
          attributes: { versionString: targetVersion },
        },
      });
      targetVer = patched.data;
    }
  } else {
    console.log(`  Creating new MAC_OS appStoreVersion ${targetVersion}...`);
    const created = await ascRequest("POST", "/v1/appStoreVersions", {
      data: {
        type: "appStoreVersions",
        attributes: {
          platform: "MAC_OS",
          versionString: targetVersion,
        },
        relationships: {
          app: {
            data: { type: "apps", id: appId },
          },
        },
      },
    });
    targetVer = created.data;
    console.log(`  Created version id=${targetVer.id}`);
  }

  const verId = targetVer.id;

  // Step C: Attach build
  console.log(`\n==> Step C: Attaching build ${matchedBuild.id} to version ${verId}...`);
  await ascRequest("PATCH", `/v1/appStoreVersions/${encodeURIComponent(verId)}/relationships/build`, {
    data: { type: "builds", id: matchedBuild.id },
  });
  console.log("  Build attached.");

  // Step D: Update localization whatsNew
  console.log(`\n==> Step D: Updating appStoreVersionLocalizations whatsNew...`);
  const locsResp = await ascRequest(
    "GET",
    `/v1/appStoreVersions/${encodeURIComponent(verId)}/appStoreVersionLocalizations?limit=50`,
  );
  for (const loc of locsResp?.data || []) {
    const locale = String(loc.attributes?.locale || "");
    const text = locale.toLowerCase().startsWith("zh") ? whatsNewZh : whatsNewEn;
    try {
      await ascRequest("PATCH", `/v1/appStoreVersionLocalizations/${encodeURIComponent(loc.id)}`, {
        data: {
          type: "appStoreVersionLocalizations",
          id: loc.id,
          attributes: { whatsNew: text },
        },
      });
      console.log(`  Updated whatsNew for locale=${locale} (locId=${loc.id})`);
    } catch (err) {
      if (err.status === 409) {
        console.log(`  Note: skipped whatsNew for locale=${locale} (HTTP 409, likely initial version): ${err.message}`);
      } else {
        throw err;
      }
    }
  }

  // Step E: Reuse or create draft reviewSubmission
  console.log("\n==> Step E: Checking draft reviewSubmissions...");
  const subsResp = await ascRequest(
    "GET",
    `/v1/apps/${encodeURIComponent(appId)}/reviewSubmissions?filter[platform]=MAC_OS&filter[state]=READY_FOR_REVIEW,UNRESOLVED_ISSUES&limit=10`,
  );
  let submission = (subsResp?.data || [])[0] || null;
  if (submission) {
    console.log(`  Reusing reviewSubmission id=${submission.id} (state=${submission.attributes?.state})`);
  } else {
    console.log("  Creating new MAC_OS reviewSubmission...");
    const createdSub = await ascRequest("POST", "/v1/reviewSubmissions", {
      data: {
        type: "reviewSubmissions",
        attributes: { platform: "MAC_OS" },
        relationships: {
          app: { data: { type: "apps", id: appId } },
        },
      },
    });
    submission = createdSub.data;
    console.log(`  Created reviewSubmission id=${submission.id}`);
  }
  const subId = submission.id;

  // Step F: Add appStoreVersion as reviewSubmissionItem if missing
  console.log(`\n==> Step F: Ensuring version ${verId} is in reviewSubmission ${subId}...`);
  const itemsResp = await ascRequest(
    "GET",
    `/v1/reviewSubmissions/${encodeURIComponent(subId)}/items?include=appStoreVersion&limit=20`,
  );
  const alreadyLinked = (itemsResp?.data || []).some(
    (item) => item.relationships?.appStoreVersion?.data?.id === verId,
  );
  if (alreadyLinked) {
    console.log("  Version is already attached to reviewSubmission.");
  } else {
    const addedItem = await ascRequest("POST", "/v1/reviewSubmissionItems", {
      data: {
        type: "reviewSubmissionItems",
        relationships: {
          reviewSubmission: { data: { type: "reviewSubmissions", id: subId } },
          appStoreVersion: { data: { type: "appStoreVersions", id: verId } },
        },
      },
    });
    console.log(`  Added reviewSubmissionItem id=${addedItem?.data?.id}`);
  }

  // Step G: Submit for review
  console.log(`\n==> Step G: Submitting reviewSubmission ${subId} for review...`);
  const submitted = await ascRequest("PATCH", `/v1/reviewSubmissions/${encodeURIComponent(subId)}`, {
    data: {
      type: "reviewSubmissions",
      id: subId,
      attributes: { submitted: true },
    },
  });
  console.log("\n=== SUBMITTED SUCCESSFULLY ===");
  console.log(
    JSON.stringify(
      {
        appId,
        versionId: verId,
        versionString: targetVersion,
        buildId: matchedBuild.id,
        buildNumber: targetBuild,
        reviewSubmissionId: submitted?.data?.id || subId,
        state: submitted?.data?.attributes?.state,
        submittedDate: submitted?.data?.attributes?.submittedDate,
      },
      null,
      2,
    ),
  );
}

main().catch((err) => {
  console.error("\nFAILED:", err.message || err);
  process.exit(1);
});
