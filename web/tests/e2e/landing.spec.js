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


test("invitation confirmation can be cancelled back to the landing page", async ({ page }) => {
  await page.route("**/api/me", route => route.fulfill({
    status: 401,
    contentType: "application/json",
    body: JSON.stringify({ message: "Требуется авторизация" })
  }));

  await page.goto("/#invite=0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef");
  await expect(page.getByTestId("activate-invitation")).toBeVisible();
  await page.getByTestId("cancel-invitation").click();

  await expect(page.getByRole("textbox", { name: "Ссылка или код приглашения" })).toBeVisible();
  await expect(page.getByTestId("activate-invitation")).toHaveCount(0);
});

test("idle invitation confirmation returns to the landing page after the timeout", async ({ page }) => {
  await page.clock.install();
  await page.route("**/api/me", route => route.fulfill({
    status: 401,
    contentType: "application/json",
    body: JSON.stringify({ message: "Требуется авторизация" })
  }));

  await page.goto("/#invite=0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef");
  await expect(page.getByTestId("activate-invitation")).toBeVisible();

  await page.clock.fastForward(14_000);
  await expect(page.getByTestId("activate-invitation")).toBeVisible();

  await page.clock.fastForward(2_000);
  await expect(page.getByRole("textbox", { name: "Ссылка или код приглашения" })).toBeVisible();
  await expect(page.getByTestId("activate-invitation")).toHaveCount(0);
});

test("the invitation timeout does not redirect the admin route", async ({ page }) => {
  await page.clock.install();
  await page.route("**/api/me", route => route.fulfill({
    status: 401,
    contentType: "application/json",
    body: JSON.stringify({ message: "Требуется авторизация" })
  }));

  await page.goto("/#/admin");
  await page.clock.fastForward(1_000);
  expect(new URL(page.url()).hash).toBe("#/admin");
});

test("invitation links do not activate until the participant clicks the confirmation button", async ({ page }) => {
  let exchangeCalls = 0;
  await page.route("**/api/me", route =>
    route.fulfill({ status: 401, contentType: "application/json", body: JSON.stringify({ message: "Требуется авторизация" }) })
  );
  await page.route("**/api/auth/participant/exchange", route => {
    exchangeCalls += 1;
    return route.fulfill({
      status: 200,
      contentType: "application/json",
      headers: { "set-cookie": "congratis_session=participant; Path=/; SameSite=Lax" },
      body: JSON.stringify({ subject_id: "1", role: "participant", csrf_token: "csrf-test" })
    });
  });
  await page.route("**/api/campaign", route => route.fulfill({
    status: 200,
    contentType: "application/json",
    body: JSON.stringify({ phase: "writing", participant_count: 20, submitted_count: 0, campaign_name: "Зимняя кампания" })
  }));
  await page.route("**/api/greetings", route => route.fulfill({
    status: 200,
    contentType: "application/json",
    body: JSON.stringify({ phase: "writing", items: [] })
  }));
  await page.route("**/api/activity", route => route.fulfill({
    status: 200,
    contentType: "application/json",
    body: JSON.stringify({ submitted_count: 0, items: [] })
  }));
  await page.route("**/api/events", route => route.fulfill({
    status: 200,
    contentType: "text/event-stream",
    body: "retry: 60000\n: connected\n\n"
  }));

  await page.goto("/#invite=explicit-activation-token");

  await expect(page.getByRole("heading", { name: "Твоё приглашение готово" })).toBeVisible();
  await expect(page.getByTestId("activate-invitation")).toHaveText("Войти на ёлку");
  expect(exchangeCalls).toBe(0);

  await page.getByTestId("activate-invitation").click();

  await expect.poll(() => exchangeCalls).toBe(1);
  await expect(page.locator("[data-testid=scene]")).toBeVisible();
  await expect(page.getByTestId("activate-invitation")).toHaveCount(0);
  await expect.poll(() => page.evaluate(() => location.hash)).toBe("");
});


test("an existing participant session does not skip invitation confirmation", async ({ page }) => {
  let meCalls = 0;
  let exchangeCalls = 0;

  // Simulate the browser arriving with a valid participant cookie.
  await page.route("**/api/me", route => {
    meCalls += 1;
    return route.fulfill({
      status: 200,
      contentType: "application/json",
      body: JSON.stringify({ subject_id: "1", role: "participant", csrf_token: "csrf-existing" })
    });
  });
  await page.route("**/api/auth/participant/exchange", route => {
    exchangeCalls += 1;
    return route.fulfill({
      status: 200,
      contentType: "application/json",
      headers: { "set-cookie": "congratis_session=participant; Path=/; SameSite=Lax" },
      body: JSON.stringify({ subject_id: "1", role: "participant", csrf_token: "csrf-test" })
    });
  });
  await page.route("**/api/campaign", route => route.fulfill({
    status: 200,
    contentType: "application/json",
    body: JSON.stringify({ phase: "writing", participant_count: 20, submitted_count: 0, campaign_name: "Зимняя кампания" })
  }));
  await page.route("**/api/greetings", route => route.fulfill({
    status: 200,
    contentType: "application/json",
    body: JSON.stringify({ phase: "writing", items: [] })
  }));
  await page.route("**/api/activity", route => route.fulfill({
    status: 200,
    contentType: "application/json",
    body: JSON.stringify({ submitted_count: 0, items: [] })
  }));
  await page.route("**/api/events", route => route.fulfill({
    status: 200,
    contentType: "text/event-stream",
    body: "retry: 60000\n: connected\n\n"
  }));

  await page.goto("/#invite=0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef");

  const confirm = page.getByTestId("activate-invitation");
  await expect(confirm).toBeVisible();
  await expect.poll(() => meCalls).toBeGreaterThan(0);

  // Restoring an existing session must not count as accepting this invitation.
  await expect(confirm).toBeVisible();
  await expect(page.locator("[data-testid=scene]")).toHaveCount(0);
  expect(exchangeCalls).toBe(0);

  await confirm.click();

  await expect.poll(() => exchangeCalls).toBe(1);
  await expect(page.locator("[data-testid=scene]")).toBeVisible();
  await expect(page.getByTestId("activate-invitation")).toHaveCount(0);
  await expect.poll(() => page.evaluate(() => location.hash)).toBe("");
});

test("failed pasted invitation keeps the input available after auth restoration", async ({ page }) => {
  let meCalls = 0;
  await page.route("**/api/me", route => {
    meCalls += 1;
    return route.fulfill({
      status: 401,
      contentType: "application/json",
      body: JSON.stringify({ message: "Требуется авторизация" })
    });
  });
  await page.route("**/api/auth/participant/exchange", route =>
    route.fulfill({
      status: 409,
      contentType: "application/json",
      body: JSON.stringify({ message: "Приглашение недействительно" })
    })
  );

  await page.goto("/");
  const input = page.getByRole("textbox", { name: "Ссылка или код приглашения" });
  const invitation = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
  await input.fill(invitation);
  await page.getByRole("button", { name: "Открыть приглашение" }).click();

  await expect(page.getByText(/Не удалось войти по приглашению/)).toBeVisible();
  await expect(input).toHaveValue(invitation);
  await expect(page.getByRole("button", { name: "Открыть приглашение" })).toBeEnabled();
  await expect.poll(() => meCalls).toBeGreaterThanOrEqual(2);
});

test("pasted invitation activates directly without a second confirmation screen", async ({ page }) => {
  let exchangeCalls = 0;
  await page.route("**/api/me", route =>
    route.fulfill({ status: 401, contentType: "application/json", body: JSON.stringify({ message: "Требуется авторизация" }) })
  );
  await page.route("**/api/auth/participant/exchange", route => {
    exchangeCalls += 1;
    return route.fulfill({
      status: 200,
      contentType: "application/json",
      headers: { "set-cookie": "congratis_session=participant; Path=/; SameSite=Lax" },
      body: JSON.stringify({ subject_id: "1", role: "participant", csrf_token: "csrf-test" })
    });
  });
  await page.route("**/api/campaign", route => route.fulfill({
    status: 200,
    contentType: "application/json",
    body: JSON.stringify({ phase: "writing", participant_count: 20, submitted_count: 0, campaign_name: "Зимняя кампания" })
  }));
  await page.route("**/api/greetings", route => route.fulfill({
    status: 200,
    contentType: "application/json",
    body: JSON.stringify({ phase: "writing", items: [] })
  }));
  await page.route("**/api/activity", route => route.fulfill({
    status: 200,
    contentType: "application/json",
    body: JSON.stringify({ submitted_count: 0, items: [] })
  }));
  await page.route("**/api/events", route => route.fulfill({
    status: 200,
    contentType: "text/event-stream",
    body: "retry: 60000\n: connected\n\n"
  }));

  await page.goto("/");
  await page.getByRole("textbox", { name: "Ссылка или код приглашения" }).fill("https://congratis.online/#invite=0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef");
  await page.getByRole("button", { name: "Открыть приглашение" }).click();

  await expect.poll(() => exchangeCalls).toBe(1);
  await expect(page.locator("[data-testid=scene]")).toBeVisible();
  await expect(page.getByTestId("activate-invitation")).toHaveCount(0);
  await expect(page.getByRole("heading", { name: "Твоё приглашение готово" })).toHaveCount(0);
});


test("a targeted session revocation returns the previous device to the login screen", async ({ page }) => {
  let meCalls = 0;
  let eventConnections = 0;
  await page.route("**/api/me", route => {
    meCalls += 1;
    if (meCalls === 1) {
      return route.fulfill({
        status: 200,
        contentType: "application/json",
        body: JSON.stringify({ subject_id: "1", role: "participant", csrf_token: "csrf-old" })
      });
    }
    return route.fulfill({
      status: 401,
      contentType: "application/json",
      body: JSON.stringify({ code: "SESSION_REVOKED", message: "Сессия отозвана" })
    });
  });
  await page.route("**/api/campaign", route => route.fulfill({
    status: 200,
    contentType: "application/json",
    body: JSON.stringify({ phase: "writing", participant_count: 20, submitted_count: 0, campaign_name: "Зимняя кампания" })
  }));
  await page.route("**/api/greetings", route => route.fulfill({
    status: 200,
    contentType: "application/json",
    body: JSON.stringify({ phase: "writing", items: [] })
  }));
  await page.route("**/api/activity", route => route.fulfill({
    status: 200,
    contentType: "application/json",
    body: JSON.stringify({ submitted_count: 0, items: [] })
  }));
  await page.route("**/api/events", route => {
    eventConnections += 1;
    return route.fulfill({
      status: 200,
      contentType: "text/event-stream",
      body: 'retry: 60000\n\nevent: session_revoked\ndata: {"target_session_id":"old-session-digest","reason":"replaced"}\n\n'
    });
  });

  await page.goto("/");
  await expect(page.locator("[data-testid=scene]")).toBeVisible();
  await expect(page.getByRole("heading", { name: "Ёлка добрых пожеланий" })).toHaveCount(1);
  await expect(page.getByRole("textbox", { name: "Ссылка или код приглашения" })).toBeVisible();
  await expect.poll(() => meCalls).toBe(2);

  // Closing EventSource on the targeted event must prevent its automatic 401 reconnect loop.
  await page.waitForTimeout(3_500);
  expect(eventConnections).toBe(1);
  await expect(page.locator("[data-testid=scene]")).toHaveCount(0);
});

test("a targeted revocation keeps a same-browser replacement cookie authenticated", async ({ page }) => {
  let meCalls = 0;
  let eventConnections = 0;
  await page.route("**/api/me", route => {
    meCalls += 1;
    return route.fulfill({
      status: 200,
      contentType: "application/json",
      body: JSON.stringify({
        subject_id: "1",
        role: "participant",
        csrf_token: meCalls === 1 ? "csrf-old" : "csrf-new"
      })
    });
  });
  await page.route("**/api/campaign", route => route.fulfill({
    status: 200,
    contentType: "application/json",
    body: JSON.stringify({ phase: "writing", participant_count: 20, submitted_count: 0, campaign_name: "Зимняя кампания" })
  }));
  await page.route("**/api/greetings", route => route.fulfill({
    status: 200,
    contentType: "application/json",
    body: JSON.stringify({ phase: "writing", items: [] })
  }));
  await page.route("**/api/activity", route => route.fulfill({
    status: 200,
    contentType: "application/json",
    body: JSON.stringify({ submitted_count: 0, items: [] })
  }));
  await page.route("**/api/events", route => {
    eventConnections += 1;
    return route.fulfill({
      status: 200,
      contentType: "text/event-stream",
      body: eventConnections === 1
        ? 'retry: 60000\n\nevent: session_revoked\ndata: {"target_session_id":"old-session-digest","reason":"replaced"}\n\n'
        : "retry: 60000\n\n: connected\n\n"
    });
  });

  await page.goto("/");
  await expect(page.locator("[data-testid=scene]")).toBeVisible();
  await expect.poll(() => meCalls).toBeGreaterThanOrEqual(2);
  await expect.poll(() => eventConnections).toBeGreaterThanOrEqual(2);
  await expect(page.locator("[data-testid=scene]")).toBeVisible();
  await expect(page.getByRole("textbox", { name: "Ссылка или код приглашения" })).toHaveCount(0);
});


test("a transient /api/me failure after session_revoked reconnects SSE without logging out", async ({ page }) => {
  let meCalls = 0;
  let eventConnections = 0;
  await page.route("**/api/me", route => {
    meCalls += 1;
    if (meCalls === 1) {
      return route.fulfill({
        status: 200,
        contentType: "application/json",
        body: JSON.stringify({ subject_id: "1", role: "participant", csrf_token: "csrf-old" })
      });
    }
    return route.fulfill({
      status: 503,
      contentType: "application/json",
      body: JSON.stringify({ message: "temporary outage" })
    });
  });
  await page.route("**/api/campaign", route => route.fulfill({
    status: 200,
    contentType: "application/json",
    body: JSON.stringify({ phase: "writing", participant_count: 20, submitted_count: 0, campaign_name: "Зимняя кампания" })
  }));
  await page.route("**/api/greetings", route => route.fulfill({
    status: 200,
    contentType: "application/json",
    body: JSON.stringify({ phase: "writing", items: [] })
  }));
  await page.route("**/api/activity", route => route.fulfill({
    status: 200,
    contentType: "application/json",
    body: JSON.stringify({ submitted_count: 0, items: [] })
  }));
  await page.route("**/api/events", route => {
    eventConnections += 1;
    return route.fulfill({
      status: 200,
      contentType: "text/event-stream",
      body: eventConnections === 1
        ? 'retry: 60000\n\nevent: session_revoked\ndata: {"target_session_id":"old-session-digest","reason":"replaced"}\n\n'
        : "retry: 60000\n\n: connected\n\n"
    });
  });

  await page.goto("/");
  await expect(page.locator("[data-testid=scene]")).toBeVisible();
  await expect.poll(() => meCalls).toBeGreaterThanOrEqual(2);
  await expect.poll(() => eventConnections).toBeGreaterThanOrEqual(2);
  await expect(page.locator("[data-testid=scene]")).toBeVisible();
  await expect(page.getByRole("textbox", { name: "Ссылка или код приглашения" })).toHaveCount(0);
});

test("a reconnect that discovers a revoked session closes the SSE retry loop", async ({ page }) => {
  let meCalls = 0;
  let eventConnections = 0;
  await page.route("**/api/me", route => {
    meCalls += 1;
    return route.fulfill({
      status: meCalls === 1 ? 200 : 401,
      contentType: "application/json",
      body: JSON.stringify(
        meCalls === 1
          ? { subject_id: "1", role: "participant", csrf_token: "csrf-old" }
          : { code: "SESSION_REVOKED", message: "Сессия отозвана" }
      )
    });
  });
  await page.route("**/api/campaign", route => route.fulfill({
    status: 200,
    contentType: "application/json",
    body: JSON.stringify({ phase: "writing", participant_count: 20, submitted_count: 0, campaign_name: "Зимняя кампания" })
  }));
  await page.route("**/api/greetings", route => route.fulfill({
    status: 200,
    contentType: "application/json",
    body: JSON.stringify({ phase: "writing", items: [] })
  }));
  await page.route("**/api/activity", route => route.fulfill({
    status: 200,
    contentType: "application/json",
    body: JSON.stringify({ submitted_count: 0, items: [] })
  }));
  await page.route("**/api/events", route => {
    eventConnections += 1;
    return route.fulfill({
      status: 401,
      contentType: "application/json",
      body: JSON.stringify({ code: "SESSION_REVOKED", message: "Сессия отозвана" })
    });
  });

  await page.goto("/");
  // Wait for the initial authenticated /api/me response before asserting the
  // participant scene; otherwise the assertion races asynchronous session restore.
  await page.waitForResponse(response =>
    response.url().includes("/api/me") && response.status() === 200
  );
  await expect(page.locator("[data-testid=scene]")).toBeVisible();
  await expect(page.getByRole("textbox", { name: "Ссылка или код приглашения" })).toBeVisible();
  await expect.poll(() => meCalls).toBe(2);

  await page.waitForTimeout(3_500);
  expect(eventConnections).toBe(1);
  await expect(page.locator("[data-testid=scene]")).toHaveCount(0);
});
