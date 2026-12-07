import { expect, test } from "@playwright/test";

test.beforeEach(async ({ page }) => {
  page.on("pageerror", error => {
    console.error("[pageerror]", error);
    throw error;
  });
});

test("guest landing shows the locked tree, validates invitation input and keeps admin entry", async ({ page }) => {
  await page.route("**/api/me", route =>
    route.fulfill({ status: 401, contentType: "application/json", body: JSON.stringify({ message: "Требуется авторизация" }) })
  );
  await page.goto("/");

  await expect(page.getByRole("heading", { name: "Ёлка добрых пожеланий" })).toBeVisible();
  const artwork = page.getByRole("img", { name: "Новогодняя ёлка, доступная по персональному приглашению" });
  await expect(artwork).toBeVisible();
  await expect(artwork).toHaveAttribute("src", "/christmas-tree.webp");
  const response = await page.request.get("/christmas-tree.webp");
  expect(response.ok()).toBeTruthy();
  expect(response.headers()["content-type"]).toContain("image/webp");

  // По макету счётчик онлайна на странице неавторизованного пользователя не показывается.
  await expect(page.getByText(/онлайн/i)).toHaveCount(0);

  await expect(page.getByRole("textbox", { name: "Ссылка или код приглашения" })).toBeVisible();
  await expect(page.getByText(/Ссылка личная, не пересылайте/)).toBeVisible();
  await page.getByRole("button", { name: "Открыть приглашение" }).click();
  await expect(page.getByText("Вставь корректную ссылку или код приглашения")).toBeVisible();

  await page.getByRole("button", { name: "Вход администратора" }).click();
  await expect(page).toHaveURL(/#\/admin$/);
  await expect(page.getByRole("heading", { name: /Вход в админку/ })).toBeVisible();
});
