import { chromium } from "playwright";
import { createServer } from "vite";
import { readFileSync } from "node:fs";
import { randomUUID } from "node:crypto";
import assert from "node:assert/strict";
const { users } = JSON.parse(readFileSync(".frick/local/credentials.json", "utf8"));
const server = await createServer({ server: { port: 0 } });
let browser;
try {
  await server.listen();
  const url = server.resolvedUrls.local[0];
  const response = await fetch(url + "@fs/" + process.cwd() + "/.frick/local/credentials.json");
  assert.notEqual(response.status, 200);
  browser = await chromium.launch();
  async function signIn(index = 0) {
    const page = await browser.newPage();
    page.setDefaultTimeout(12000);
    await page.goto(url);
    await page.getByLabel("Handle").fill(users[index].handle);
    await page.getByLabel("Password").fill(users[index].password);
    await page.getByRole("button", { name: "Sign in" }).click();
    await page.getByText("Connected", { exact: true }).waitFor();
    return page;
  }
  const a = await signIn();
  const b = await signIn();
  const title = "Test " + randomUUID();
  await a.getByLabel("New item").fill(title);
  await a.getByRole("button", { name: "Add" }).click();
  await b.getByLabel(title).click();
  await b.locator("label", { hasText: title }).locator("input:checked").waitFor();
  await a.locator("label", { hasText: title }).locator("input:checked").waitFor();
  console.log("Two independent sessions observed the create and completion.");
  const guest = await signIn(1);
  const note = "Private " + randomUUID();
  await a.getByLabel("New note").fill(note);
  await a.getByRole("button", { name: "Create note" }).click();
  const article = a.locator("article", { hasText: note });
  await article.getByText("Invite editor").click();
  assert.equal(await guest.getByLabel(note).count(), 0);
  await guest.getByLabel("Invitation").fill(await a.locator("code").innerText());
  await guest.getByText("Join", { exact: true }).click();
  await guest.getByLabel(note).click();
  await article.locator("input:checked").waitFor();
  await article.getByText("Members").click();
  await article.getByText(/^Remove /).click();
  await guest.getByLabel(note).waitFor({ state: "detached" });
  console.log("Two accounts shared, edited and revoked a private note live.");
} finally {
  await browser?.close();
  await server.close();
}
