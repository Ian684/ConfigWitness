// Run against Chromium or Edge with Node.js 22+ and a built ConfigWitness binary.
import assert from "node:assert/strict";
import {execFileSync, spawn} from "node:child_process";
import {once} from "node:events";
import {cp, mkdtemp, readFile, rm, writeFile} from "node:fs/promises";
import {tmpdir} from "node:os";
import {join, resolve} from "node:path";
import {createInterface} from "node:readline";
import {setTimeout as delay} from "node:timers/promises";
import {fileURLToPath} from "node:url";

const root = fileURLToPath(new URL("..", import.meta.url));
const executable = process.platform === "win32" ? "configwitness.exe" : "configwitness";
const binary = resolve(process.env.CW_TEST_BIN ?? join(process.env.CARGO_TARGET_DIR ?? join(root, "target"), "debug", executable));
const browser = process.env.CW_TEST_BROWSER;
assert(browser, "Set CW_TEST_BROWSER to the path to Chromium, Chrome or Edge");

async function waitFor(task, description, timeout = 15_000) {
  const deadline = performance.now() + timeout;
  do {
    const result = await task();
    if (result) return result;
    await delay(50);
  } while (performance.now() < deadline);
  throw new Error("Timed out waiting for " + description);
}

async function connect(endpoint) {
  const socket = new WebSocket(endpoint);
  await new Promise((resolve, reject) => {
    socket.addEventListener("open", resolve, {once: true});
    socket.addEventListener("error", reject, {once: true});
  });
  const pending = new Map();
  let sequence = 0;
  socket.addEventListener("message", ({data}) => {
    const message = JSON.parse(data);
    const response = pending.get(message.id);
    if (!response) return;
    pending.delete(message.id);
    response(message);
  });
  socket.addEventListener("close", () => {
    for (const respond of pending.values()) respond({error:{message:"Browser disconnected"}});
    pending.clear();
  });
  return {
    close: () => socket.close(),
    async command(method, params) {
      const id = ++sequence;
      let timer;
      try {
        const {result, error} = await new Promise((resolve, reject) => {
          timer = setTimeout(() => reject(new Error("Browser command timed out: " + method)), 10_000);
          pending.set(id, resolve);
          socket.send(JSON.stringify({id, method, params}));
        });
        if (error) throw new Error(error.message);
        return result;
      } finally {
        clearTimeout(timer);
        pending.delete(id);
      }
    }
  };
}

const scratch = await mkdtemp(join(tmpdir(), "cw-studio-browser-"));
const children = [];
let cdp;
try {
  const project = join(scratch, "fixture");
  const fixtures = join(root, "fixtures", "workspace");
  await cp(fixtures, project, {recursive: true});
  await writeFile(join(project, "comparison-base.yaml"), "services:\n  api:\n    environment:\n      PORT: '8077'\n");
  await writeFile(join(project, "wide_settings.py"),
    "from pydantic_settings import BaseSettings\n\nclass WideSettings(BaseSettings):\n    upper_limit: int = 9223372036854775807\n");
  const git = (...args) => execFileSync("git", [
    "-c", "user.name=ConfigWitness fixture", "-c", "user.email=fixture@example.invalid",
    "-c", "commit.gpgsign=false", "-c", "core.autocrlf=false", ...args
  ], {cwd: project, stdio: "ignore"});
  git("init", "-q");
  const sample = join(project, ".env.example");
  const expected = await readFile(sample, "utf8");
  await writeFile(sample, expected.replace("HOST_PORT=8080", "HOST_PORT=8081"));
  git("add", ".");
  git("commit", "-qm", "base");
  await writeFile(sample, expected);
  git("add", ".");
  git("commit", "-qm", "head");
  git("switch", "-qc", "passing-fixture");
  await writeFile(sample, expected.replace("HOST_PORT=8080", "HOST_PORT=9080"));
  git("add", ".");
  git("commit", "-qm", "passing port");
  git("switch", "-q", "-");

  const studio = spawn(binary, ["studio", "--root", project, "--rules", join(fixtures, "repair.rules.json"),
    "--domain", join(fixtures, "repair.domain.json"), "--observations", join(fixtures, "coverage-observations.json"),
    "--compare-scenario", join(fixtures, "scenario-testing.json"), "--drift-policy", join(fixtures, "drift-policy.json")],
    {windowsHide:true, stdio:["ignore", "pipe", "inherit"]});
  children.push(studio);
  const lines = createInterface({input: studio.stdout});
  const endpoint = await Promise.race([
    once(lines, "line").then(([line]) => line),
    once(studio, "exit").then(([code]) => { throw new Error("Studio exited with " + code); }),
    delay(10_000, null, {ref:false}).then(() => { throw new Error("Studio did not announce a session"); })
  ]);
  const profile = join(scratch, "browser");
  const chromium = spawn(browser, [
    "--headless", "--no-first-run", "--no-default-browser-check", "--disable-background-networking",
    "--remote-debugging-port=0", "--user-data-dir=" + profile, "--window-size=1280,900", "about:blank"
  ], {windowsHide:true, stdio:["ignore", "ignore", "pipe"]});
  children.push(chromium);
  let announcedPort;
  const startup = [];
  createInterface({input:chromium.stderr}).on("line", (line) => {
    const port = /^DevTools listening on ws:\/\/127\.0\.0\.1:(\d+)\//.exec(line);
    if (port) announcedPort = port[1];
    if (startup.length === 12) startup.shift();
    startup.push(line.slice(0, 500));
  });
  // Fail immediately on a missing executable instead of emitting an unhandled child-process error.
  await once(chromium, "spawn");
  let port;
  try {
    port = await waitFor(async () => {
      if (chromium.exitCode !== null || chromium.signalCode !== null) {
        throw new Error("Browser exited with " + (chromium.exitCode ?? chromium.signalCode));
      }
      if (announcedPort) return announcedPort;
      try { return (await readFile(join(profile, "DevToolsActivePort"), "utf8")).split("\n")[0].trim(); }
      catch (error) { if (!["ENOENT", "EBUSY"].includes(error.code)) throw error; }
    }, "the browser debug port", 45_000);
  } catch (error) {
    throw new Error(error.message + "\n" + startup.join("\n"), {cause:error});
  }
  const target = await waitFor(async () => {
    if (chromium.exitCode !== null) throw new Error("Browser exited with " + chromium.exitCode);
    let response;
    try {
      response = await fetch("http://127.0.0.1:" + port + "/json/list", {signal:AbortSignal.timeout(5_000)});
    } catch (error) {
      if (error instanceof TypeError || error.name === "TimeoutError") return;
      throw error;
    }
    if (!response.ok) return;
    return (await response.json()).find((entry) => entry.type === "page" && entry.webSocketDebuggerUrl);
  }, "the browser debug endpoint", 25_000);
  cdp = await connect(target.webSocketDebuggerUrl);
  const {product} = await cdp.command("Browser.getVersion");
  console.log("Studio browser:", product);
  await cdp.command("Page.navigate", {url:endpoint});

  async function evaluate(fn, ...args) {
    const response = await cdp.command("Runtime.evaluate", {
      expression: "(" + fn + ")(..." + JSON.stringify(args) + ")", returnByValue:true
    });
    if (response.exceptionDetails) throw new Error(response.exceptionDetails.exception?.description ?? "Browser evaluation failed");
    return response.result.value;
  }
  const contains = (selector, value) => waitFor(
    () => evaluate((selector, value) => document.querySelector(selector)?.textContent.includes(value), selector, value),
    selector + " to contain " + value
  );
  const click = (selector, label) => waitFor(
    () => evaluate((selector, label) => {
      const node = [...document.querySelectorAll(selector)].find((node) => node.textContent.trim() === label);
      if (node && node.getClientRects().length) { node.click(); return true; }
    }, selector, label), "button " + label
  );
  const field = (selector, value, event = "change") => waitFor(
    () => evaluate((selector, value, event) => {
      const input = document.querySelector(selector);
      if (!input) return false;
      input.value = value;
      input.dispatchEvent(new Event(event, {bubbles:true}));
      return true;
    }, selector, value, event), "field " + selector
  );
  const page = async (name) => {
    await click("#navigation button", name);
    await contains("h1", name);
    await contains('#navigation button[aria-current="page"]', name);
  };
  const accessible = (role, name) => waitFor(async () => {
    const {nodes} = await cdp.command("Accessibility.getFullAXTree");
    return nodes.some((node) => !node.ignored && node.role?.value === role &&
      (name === undefined || node.name?.value === name));
  }, name ? `accessible ${role} ${name}` : `accessible ${role}`);

  await contains("#status", "Analysis complete");
  await contains("#main", "synthetic-demo");
  await accessible("navigation", "Studio");
  await accessible("main");
  await accessible("heading", "Overview");
  await accessible("combobox", "Workspace");
  await accessible("status");
  await page("Counterexample Lab");
  await click("#main button", "Search finite domain");
  await contains("#main", "Verified assignment");
  await click("#main summary", "Edit finite domain");
  await click("#main button", "Load demo domain");
  const loadedDomain = await waitFor(() => evaluate(
    () => document.querySelector('textarea[aria-label="Finite domain JSON"]')?.value), "loaded domain");
  await field('textarea[aria-label="Finite domain JSON"]', "{invalid", "input");
  await click("#main button", "Search finite domain");
  await contains("#status", "Finite domain JSON is invalid.");
  const restricted = JSON.parse(loadedDomain);
  restricted.variables[0].values = restricted.variables[0].values.slice(0, 1);
  await field('textarea[aria-label="Finite domain JSON"]', JSON.stringify(restricted), "input");
  await click("#main button", "Search finite domain");
  await contains("#main .state.unsat", "unsat");
  const wideDomain = JSON.parse(loadedDomain);
  for (const [name, marker] of [["UPPER_LIMIT", "CW_INT64_MAX"], ["LOWER_LIMIT", "CW_INT64_MIN"]]) {
    const key = {scope:"service", owner:"api", name};
    const value = {state:"known", value:{type:"integer", value:marker}};
    wideDomain.variables.push({key, weight:1, values:[value]});
    wideDomain.baseline.push({key, value});
  }
  const wideJson = JSON.stringify(wideDomain)
    .replaceAll('"CW_INT64_MAX"', "9223372036854775807")
    .replaceAll('"CW_INT64_MIN"', "-9223372036854775808");
  await field('textarea[aria-label="Finite domain JSON"]', wideJson, "input");
  await click("#main button", "Search finite domain");
  await contains("#main", "9223372036854775807");
  await contains("#main", "-9223372036854775808");
  await cdp.command("Browser.setDownloadBehavior", {behavior:"allow", downloadPath:scratch});
  await click("#main button", "Export witness");
  const wideWitness = await waitFor(async () => {
    try { return await readFile(join(scratch, "witness.json"), "utf8"); }
    catch (error) { if (error.code !== "ENOENT") throw error; }
  }, "exact integer witness download");
  assert.match(wideWitness, /"value":\s*9223372036854775807[\s,}]/);
  assert.match(wideWitness, /"value":\s*-9223372036854775808[\s,}]/);
  await field("#workspace", "local");
  await click("#analyze", "Analyze");
  await contains("#status", "Analysis complete");
  await page("Overview");
  await contains("#main", "Scanned files");
  await page("Config Explorer");
  await accessible("combobox", "Scope");
  await accessible("combobox", "Value state");
  await field("#config-scope", "host_interpolation");
  await waitFor(() => evaluate(() => {
    const rows = [...document.querySelectorAll("#main tbody tr")];
    return rows.length && rows.every((row) => row.cells[1].textContent.startsWith("host_interpolation:"))
      && document.activeElement.id === "config-scope";
  }), "scope filter rows and focus");
  await field("#config-value-state", "known");
  await waitFor(() => evaluate(() => {
    const rows = [...document.querySelectorAll("#main tbody tr")];
    return rows.length && rows.every((row) => row.cells[2].textContent === "known")
      && document.activeElement.id === "config-value-state";
  }), "value state filter rows and focus");
  await field("#config-scope", "");
  await field("#config-value-state", "");
  await field("#global-search", "HOST_PORT", "input");
  await click("#main button", "HOST_PORT");
  await contains("#inspector", ".env.example:");
  await click("#main summary", "Source files");
  await click("#source-files button", ".env.example");
  await contains("#inspector", ".env.example:1:1");
  await contains("#inspector", "AUTH_TOKEN");
  await contains("#inspector", "redacted");
  assert(!(await evaluate(() => document.querySelector("#inspector").textContent.includes("workspace-example-canary"))));
  assert.equal(await evaluate(() => document.activeElement.textContent), ".env.example");
  await accessible("complementary", ".env.example");
  await click("#inspector button", "Close");
  assert(await evaluate(() => document.querySelector("#inspector").hidden && document.activeElement.textContent === ".env.example"));
  await click("#source-files summary", "nested");
  await click("#source-files button", "keep.toml");
  await contains("#inspector", "nested/keep.toml");
  assert(!(await evaluate(() => document.querySelector("#source-files").textContent.includes("omit.toml"))));
  await click("#main button", "Clear file filter");
  assert(await evaluate(() => document.activeElement.matches("#source-files > summary")
    && document.querySelector("#inspector").hidden));
  await field("#global-search", "upper_limit", "input");
  await contains("#main tbody", "9223372036854775807");
  await field("#global-search", "HOST_PORT", "input");
  await page("Dependency Graph");
  await click("#main button", "host_interpolation:workspace HOST_PORT");
  await contains("#inspector", "Dependency evidence");
  await accessible("combobox", "Slice direction");
  const graphImage = await waitFor(() => evaluate(() => {
    const canvas = document.querySelector("#main canvas");
    if (!canvas || canvas.width !== Math.floor(canvas.clientWidth * devicePixelRatio)) return;
    if (canvas.getContext("2d").getImageData(0, 0, canvas.width, canvas.height).data.some((value) => value)) {
      return canvas.toDataURL();
    }
  }), "rendered dependency canvas");
  await click('#main button[aria-label="Zoom in"]', "+");
  assert.notEqual(await evaluate(() => document.querySelector("#main canvas").toDataURL()), graphImage);
  await field('input[aria-label="Filter graph by key"]', "no-fixture-key-matches", "input");
  await click("#main button", "Filter");
  await contains("#main", "No matching connections.");
  assert.equal(await evaluate(() => document.querySelector("#main canvas")), null);
  await field('input[aria-label="Filter graph by key"]', "HOST_PORT", "input");
  await field('select[aria-label="Slice direction"]', "forward");
  await click("#main button", "host_interpolation:workspace HOST_PORT");
  await field('select[aria-label="Slice direction"]', "backward");
  await contains("#main", "No matching connections.");
  await field('input[aria-label="Filter graph by key"]', "", "input");
  await click("#main button", "Filter");
  await page("Semantic Diff");
  await field('input[aria-label="Base revision"]', "missing-revision");
  await click("#main button", "Compare");
  await contains("#status", "could not be analyzed");
  await field('input[aria-label="Base revision"]', "HEAD~1");
  await click("#main button", "Compare");
  await contains("#main", "8081");
  await contains("#main", "8080");
  await click("#main button", "host_interpolation:workspace HOST_PORT");
  await contains("#inspector", "Head downstream");
  assert(await evaluate(() => [...document.querySelectorAll("#main tbody tr")]
    .some((row) => row.cells[0]?.textContent === "CW005 · published-port" && row.cells[1]?.textContent === "Persistent")));
  await field('input[aria-label="Base revision"]', "HEAD");
  await field('input[aria-label="Head revision"]', "passing-fixture");
  await click("#main button", "Compare");
  await waitFor(() => evaluate(() => [...document.querySelectorAll("#main tbody tr")]
    .some((row) => row.cells[0]?.textContent === "CW005 · published-port" && row.cells[1]?.textContent === "Fixed")), "fixed Git finding");
  await click("#main button", "CW005 · published-port");
  await contains("#inspector", "compose.yaml:");
  assert.equal(await evaluate(() => document.querySelector('input[aria-label="Head revision"]').value), "passing-fixture");
  await field('input[aria-label="Base revision"]', "passing-fixture");
  await field('input[aria-label="Head revision"]', "HEAD");
  await click("#main button", "Compare");
  await waitFor(() => evaluate(() => [...document.querySelectorAll("#main tbody tr")]
    .some((row) => row.cells[0]?.textContent === "CW005 · published-port" && row.cells[1]?.textContent === "New")), "new Git finding");
  await page("Findings Inspector");
  await accessible("combobox", "Finding status");
  await field('select[aria-label="Finding status"]', "proven_in_model");
  await waitFor(() => evaluate(() => {
    const badges = [...document.querySelectorAll("#main table tbody .state")];
    return badges.length > 0 && badges.every((item) => item.textContent === "proven in model");
  }), "the proven-finding filter");
  await field('select[aria-label="Finding status"]', "");
  await waitFor(() => evaluate(() => {
    const node = [...document.querySelectorAll("#main button")]
      .find((node) => /^CW005 · published-port · \S/.test(node.textContent.trim()));
    if (node && node.getClientRects().length) { node.click(); return true; }
  }), "finding button with its key");
  await contains("#inspector", "published-port");
  await page("Counterexample Lab");
  await field('input[aria-label="Rule identifier (optional)"]', "", "input");
  await click("#main button", "Search finite domain");
  await contains("#main", "published-port");
  await contains("#main", "protect-worker-port");
  await contains("#main .state.unsat", "unsat");
  await contains("#main .state.sat", "sat");
  await page("Repair Lab");
  await click("#main button", "Preview");
  await contains("#main", "+HOST_PORT=9080");
  await contains("#main", "Keys changed");
  await contains("#main", "Downstream settings");
  assert(await evaluate(() => ![...document.querySelectorAll("#main button")]
    .some((button) => button.textContent === "Apply verified candidate")));
  assert.equal(await readFile(sample, "utf8"), expected);
  await page("Scenario & Coverage");
  await contains("#main", "Executed combinations");
  await click("#main button", "Compare configured scenarios");
  await contains("#main", "CW008");
  await click("#main button", "Copy launch scenario");
  await field('input[aria-label="Scenario ID"]', "review-draft", "input");
  await click("#main button", "Analyze draft");
  await contains("#main", "Draft result");
  await contains("#main", "review-draft");
  assert(!(await evaluate(() => document.querySelector(".hero").textContent.includes("review-draft"))));
  await cdp.command("Browser.setDownloadBehavior", {behavior:"allow", downloadPath:scratch});
  await click("#main button", "Download draft");
  const draftPath = join(scratch, "scenario-draft.json");
  const downloaded = await waitFor(async () => {
    try { return JSON.parse(await readFile(draftPath, "utf8")); }
    catch (error) { if (error.code !== "ENOENT") throw error; }
  }, "scenario draft download");
  assert.equal(downloaded.schema_version, "configwitness-scenario-draft/1");
  assert.equal(downloaded.draft.id, "review-draft");
  await click("#main button", "Discard draft");
  const {root: draftDocument} = await cdp.command("DOM.getDocument");
  const {nodeId: draftInput} = await cdp.command("DOM.querySelector", {
    nodeId:draftDocument.nodeId, selector:'input[aria-label="Import a scenario draft"]'
  });
  await cdp.command("DOM.setFileInputFiles", {nodeId:draftInput, files:[draftPath]});
  await waitFor(() => evaluate(() => document.querySelector('input[aria-label="Scenario ID"]')?.value === "review-draft"), "restored draft");
  await field('input[aria-label="Scenario ID"]', "testing", "input");
  await field('textarea[aria-label="Compose files"]', "with-declared-env.yaml", "input");
  await field('textarea[aria-label="Compose environment files"]', "declared.env", "input");
  await field('input[aria-label="Host and process metadata path"]', "scenario-environment.json", "input");
  await click("#main button", "Compare draft with launch");
  await contains("#draft-comparison", "CW008 · service-port");
  await click("#draft-comparison button", "CW008 · service-port");
  await contains("#inspector", "with-declared-env.yaml:");

  const baseDraftPath = join(scratch, "comparison-base.json");
  await writeFile(baseDraftPath, JSON.stringify({schema_version: "configwitness-scenario-draft/1", draft: {
    id: "workspace", profiles: [], compose_files: ["comparison-base.yaml"], env_files: [],
    environment_ref: null, image_metadata_ref: null,
  }}));
  const {root: comparisonDocument} = await cdp.command("DOM.getDocument");
  const {nodeId: baseInput} = await cdp.command("DOM.querySelector", {
    nodeId: comparisonDocument.nodeId, selector: 'input[aria-label="Import comparison base draft"]',
  });
  assert.ok(baseInput, "The draft editor has a separate comparison-base import");
  await cdp.command("DOM.setFileInputFiles", {nodeId: baseInput, files: [baseDraftPath]});
  await contains("#main", "Base draft loaded: workspace");
  await click("#main button", "Compare drafts");
  await contains("#draft-comparison", "CW008 · intentional-difference");
  await click("#draft-comparison button", "CW008 · intentional-difference");
  await contains("#inspector", "comparison-base.yaml:");
  await contains("#inspector", "with-declared-env.yaml:");
  await click("#main button", "Use launch scenario as base");
  await click("#main button", "Compare draft with launch");
  await contains("#draft-comparison", "CW008 · service-port");
  assert(!(await evaluate(() => document.querySelector("#draft-comparison").textContent.includes("intentional-difference"))));
  await field('input[aria-label="Scenario ID"]', "testing-revised", "input");
  assert(await evaluate(() => !document.querySelector("#draft-comparison")
    && document.activeElement.id === "draft-id"));
  await page("Benchmark & Replay");
  await contains("#main", "No replay receipt in this session.");
  const evidence = JSON.parse(await readFile(join(root, "benchmarks", "raw", "repair-replay-windows-wsl-20261128.json"), "utf8"));
  const receipt = join(scratch, "replay.json");
  await writeFile(receipt, JSON.stringify(evidence.replay));
  const {root: documentNode} = await cdp.command("DOM.getDocument");
  const {nodeId} = await cdp.command("DOM.querySelector", {nodeId:documentNode.nodeId, selector:'input[type="file"]'});
  await cdp.command("DOM.setFileInputFiles", {nodeId, files:[receipt]});
  await contains("#main", "Imported receipt");
  await contains("#main", "replay_confirmed");
  const malformedReceipt = join(scratch, "invalid-replay.json");
  await writeFile(malformedReceipt, JSON.stringify({schema_version:"configwitness-replay/1", status:"replay_confirmed", reason:{nested:"invalid"}}));
  const {nodeId: refreshedFile} = await cdp.command("DOM.querySelector", {nodeId:documentNode.nodeId, selector:'input[type="file"]'});
  await cdp.command("DOM.setFileInputFiles", {nodeId:refreshedFile, files:[malformedReceipt]});
  await contains("#status", "Invalid replay receipt");
  await contains("#main", "replay_confirmed");
  await click("#main button", "Load recorded benchmark");
  await contains("#main", "scan_1000");
  await field("#benchmark-selection", "compose-cw004-holdout-windows-20261128-nested-validation");
  await contains("#main", "Incomplete");
  await field("#benchmark-selection", "drift-holdout-windows-20261128");
  await contains("#main", "Passed");
  const mutationId = "parser-mutation-windows-20261128";
  await field("#benchmark-selection", mutationId);
  await click("#main summary", "Raw results");
  await contains("#main details pre", '"rounds_per_parser": 100000');
  await cdp.command("Browser.setDownloadBehavior", {behavior:"allow", downloadPath:scratch});
  await click("#main button", "Download benchmark JSON");
  const downloadedBenchmark = await waitFor(async () => {
    try { return await readFile(join(scratch, mutationId + ".json"), "utf8"); }
    catch (error) { if (error.code !== "ENOENT") throw error; }
  }, "benchmark JSON download");
  assert.equal(downloadedBenchmark,
    await readFile(join(root, "benchmarks", "raw", mutationId + ".json"), "utf8"));
  await page("Reports & Settings");
  await field('select[aria-label="Theme"]', "light");
  assert.equal(await evaluate(() => document.documentElement.dataset.theme), "light");
  assert.equal(await evaluate(() => document.activeElement.id), "studio-theme");
  await cdp.command("Browser.setDownloadBehavior", {behavior:"allow", downloadPath:scratch});
  await click("#main button", "SARIF");
  const sarif = await waitFor(async () => {
    try { return await readFile(join(scratch, "configwitness.sarif"), "utf8"); }
    catch (error) { if (error.code !== "ENOENT") throw error; }
  }, "SARIF download");
  const cliSarif = execFileSync(binary, ["scan", project, "--rules", join(fixtures, "repair.rules.json"), "--format", "sarif"], {encoding:"utf8"});
  assert.deepEqual(JSON.parse(sarif), JSON.parse(cliSarif));
  assert(!sarif.includes("workspace-example-canary"));
  await click("#main button", "JSON");
  const jsonReport = await waitFor(async () => {
    try { return await readFile(join(scratch, "configwitness.json"), "utf8"); }
    catch (error) { if (error.code !== "ENOENT") throw error; }
  }, "exact JSON report download");
  assert.match(jsonReport, /"value":\s*9223372036854775807[\s,}]/);
  await contains("#main", "Concurrent jobs");
  await contains("#main", "Session capabilities");
  assert(!(await evaluate(() => Array.from(document.querySelectorAll("#main button"))
    .some((button) => button.textContent === "Download demo PNG"))));
  await click("#main button", "Load offline documentation");
  await click("#main summary", "Support matrix");
  await contains("#support-matrix[open] pre", "Supported static semantics");
  await click("#main summary", "Security model");
  await contains("#security-model[open] pre", "binds loopback");
  await contains("#security-model[open] pre", "requires a random session token");
  await click("#main button", "Clear session cache");
  await contains("dialog[open]", "Clear session cache?");
  assert.equal(await evaluate(() => document.activeElement.textContent), "Cancel");
  await click("dialog[open] button", "Cancel");
  await waitFor(() => evaluate(() => document.activeElement.textContent === "Clear session cache"), "cache dialog focus return");
  assert(await evaluate(() => Array.from(document.querySelectorAll("#main button"))
    .some((button) => button.textContent === "SARIF")));
  await click("#main button", "Clear session cache");
  await click("dialog[open] button", "Clear cached results");
  await contains("#status", "Session cache cleared.");
  await contains("#main", "Analyze a workspace first.");
  await click("#analyze", "Analyze");
  await contains("#status", "Analysis complete");
  assert(await evaluate(() => Array.from(document.querySelectorAll("#main button"))
    .some((button) => button.textContent === "SARIF")));
  console.log("Studio browser smoke passed across all ten views.");

  for (const width of [390, 320]) {
    await cdp.command("Emulation.setDeviceMetricsOverride", {
      width, height: 844, deviceScaleFactor: 1, mobile: true,
    });
    const nav = await evaluate(() =>
      Array.from(document.querySelectorAll("#navigation button"), (button) => button.textContent)
    );
    for (const name of nav) {
      await page(name);
      const metrics = await evaluate(() => ({
        viewport: document.documentElement.clientWidth,
        page: document.documentElement.scrollWidth,
      }));
      assert.equal(metrics.viewport, width);
      assert(metrics.page <= width + 1, name + " overflows at " + width + " px: " + metrics.page);
    }
  }
  await page("Config Explorer");
  await click("#source-files > summary", "Source files");
  await click("#source-files button", ".env.example");
  await contains("#inspector", "Setting evidence");
  assert((await evaluate(() => document.documentElement.scrollWidth)) <= 321, "Open file evidence reflows at 320 px");
  await page("Reports & Settings");
  const {root: mobileDocument} = await cdp.command("DOM.getDocument");
  const {nodeId: workspaceNode} = await cdp.command("DOM.querySelector", {
    nodeId: mobileDocument.nodeId, selector: "#workspace",
  });
  const accessibleName = async () => {
    const {nodes} = await cdp.command("Accessibility.getPartialAXTree", {
      nodeId: workspaceNode, fetchRelatives: false,
    });
    return nodes[0].name?.value;
  };
  assert.equal(await accessibleName(), "Workspace");
  await field('select[aria-label="Language"]', "zh");
  assert.equal(await accessibleName(), "工作區");
  await field('select[aria-label="語言"]', "en");

  const focused = await evaluate(() => {
    document.querySelector("#navigation button").focus();
    return document.activeElement.textContent;
  });
  assert.equal(focused, "Overview");
  const space = {key: " ", code: "Space", windowsVirtualKeyCode: 32};
  await cdp.command("Input.dispatchKeyEvent", {type: "keyDown", text: " ", ...space});
  await cdp.command("Input.dispatchKeyEvent", {type: "keyUp", ...space});
  await contains("h1", "Overview");
  assert.equal(await evaluate(() => document.activeElement.id), "main");
  await field("#workspace", "demo");
  await click("#analyze", "Analyze");
  await contains("#status", "Analysis complete");
  await contains("#main .hero", "synthetic-demo");
  const demoFindings = await waitFor(() => evaluate(() =>
    document.querySelectorAll(".metric strong")[3]?.textContent || null), "demo finding count");
  await page("Reports & Settings");
  await click("#main button", "Download demo PNG");
  const demoPng = await waitFor(async () => {
    try { return await readFile(join(scratch, "configwitness-demo.png")); }
    catch (error) { if (error.code !== "ENOENT") throw error; }
  }, "synthetic demo PNG download");
  assert.equal(demoPng.subarray(0, 8).toString("hex"), "89504e470d0a1a0a");
  assert.equal(demoPng.readUInt32BE(16), 1120);
  assert.equal(demoPng.readUInt32BE(20), 425 + 58 * Math.min(6, Number(demoFindings)));
  assert(demoPng.length > 4096);
  assert.deepEqual(await evaluate(() => performance.getEntriesByType("resource")
    .map((entry) => new URL(entry.name))
    .filter((url) => (url.protocol === "http:" || url.protocol === "https:") && url.origin !== location.origin)
    .map((url) => url.origin)), [], "Studio loads its resources from the loopback origin");
  console.log("Studio mobile reflow and keyboard controls passed.");
} finally {
  cdp?.close();
  for (const child of children.reverse()) {
    if (child.exitCode === null && child.pid) {
      const exited = once(child, "exit");
      child.kill();
      await Promise.race([exited, delay(2_000)]);
    }
  }
  await rm(scratch, {recursive:true, force:true, maxRetries:5, retryDelay:200});
}
