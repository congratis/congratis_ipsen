import { expect, test } from "@playwright/test";

const participant = { subject_id: "1", role: "participant", csrf_token: "csrf-test" };
const admin = { subject_id: "admin", role: "admin", csrf_token: "csrf-admin" };

// Keep E2E fixtures aligned with the phase-discriminated API DTO.
function presentationResponse(items) {
  return {
    phase: "presentation",
    items: items.map(item => ({
      id: item.id || `fixture-${item.ornament_number}`,
      ornament_number: item.ornament_number,
      message: item.message,
      author: {
        display_name: item.display_name || "",
        surname: item.surname || "",
        first_name: item.first_name || "",
        avatar_url: item.avatar_url || null
      },
      like_count: item.like_count || 0
    }))
  };
}

function activityResponse(items, submittedCount = items.length) {
  return {
    submitted_count: submittedCount,
    items: items.map((item, index) => ({
      participant_number: item.participant_number ?? item.ornament_number,
      author: {
        display_name: item.display_name || "Участник",
        surname: item.surname || "",
        first_name: item.first_name || "",
        avatar_url: item.avatar_url || null
      },
      submitted_at: item.submitted_at || items.length - index
    }))
  };
}

// Writing has a deliberately private DTO: only the participant's own greeting is returned.
function writingResponse(items) {
  return {
    phase: "writing",
    items: items.map(item => ({
      ...item,
      author: item.author || {
        display_name: "Иван Иванов",
        surname: "Иванов",
        first_name: "Иван",
        avatar_url: null
      }
    }))
  };
}

// Voting DTO deliberately has no author, avatar, like count, or participant identifiers.
function votingResponse(items) {
  return { phase: "voting", items };
}

// Keep EventSource deterministic in tests: a finite mocked SSE response otherwise
// closes immediately and races the invitation exchange with an artificial /api/me probe.
async function mockEventSource(page) {
  await page.addInitScript(() => {
    class MockEventSource {
      static instances = [];
      listeners = new Map();
      constructor(url) {
        this.url = url;
        MockEventSource.instances.push(this);
      }
      addEventListener(name, callback) {
        const listeners = this.listeners.get(name) || [];
        listeners.push(callback);
        this.listeners.set(name, listeners);
        if (name === "error") window.__congratisErrorListenerReady = true;
      }
      removeEventListener(name, callback) {
        this.listeners.set(name, (this.listeners.get(name) || []).filter(item => item !== callback));
      }
      close() {}
    }
    window.EventSource = MockEventSource;
    window.__congratisErrorListenerReady = false;
    window.__hasCongratisEventListener = name =>
      MockEventSource.instances.some(source => (source.listeners.get(name) || []).length > 0);
    window.__emitCongratisEvent = name => {
      for (const source of MockEventSource.instances) {
        for (const callback of source.listeners.get(name) || []) callback(new Event(name));
      }
    };
  });
}

test.beforeEach(async ({ page }) => {
  page.on("console", message => console.log("[console]", message.type(), message.text()));
  page.on("pageerror", error => {
    console.error("[pageerror]", error);
    throw error;
  });
  page.route("**/api/admin/campaigns", route => route.fulfill({
    status: 200,
    contentType: "application/json",
    body: JSON.stringify([{
      id: "legacy-default",
      phase: "writing",
      name: "Системная кампания",
      participant_count: 20,
      submitted_count: 0,
      online_count: 0
    }])
  }));
  page.route("**/api/admin/campaigns/*/participants", route => route.fulfill({ status: 200, contentType: "application/json", body: "[]" }));
  page.route("**/api/greetings", route => route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify(presentationResponse([])) }));
  page.route("**/api/activity", route => route.fulfill({
    status: 200,
    contentType: "application/json",
    body: JSON.stringify({ submitted_count: 0, items: [] })
  }));
  page.route("**/api/leaderboard", route => route.fulfill({ status: 200, contentType: "application/json", body: "[]" }));
  page.route("**/api/campaign", route => route.fulfill({
    status: 200,
    contentType: "application/json",
    body: JSON.stringify({ phase: "presentation", participant_count: 20, submitted_count: 0, campaign_name: "Зимняя кампания" })
  }));
  page.route("**/api/events", route => route.fulfill({
    status: 200,
    contentType: "text/event-stream",
    body: "retry: 60000\n: connected\n\n"
  }));
  page.on("response", response => {
    if (response.url().includes("/api/")) {
      console.log("[api]", response.status(), response.url());
    }
  });
});

async function mockParticipantSession(page, { exchangeStatus = 200, participantCount = 20, meUser = null } = {}) {
  // Before invitation exchange the browser is anonymous; afterwards /api/me
  // must reflect the participant cookie. SSE reconnect checks use this endpoint
  // to distinguish a transient EventSource failure from an actually expired session.
  let participantSessionEstablished = false;
  await page.route("**/api/me", route => {
    const user = meUser || (participantSessionEstablished ? participant : null);
    return user
      ? route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify(user) })
      : route.fulfill({ status: 401, contentType: "application/json", body: JSON.stringify({ message: "Требуется авторизация" }) });
  });
  await page.route("**/api/auth/participant/exchange", route => {
    if (exchangeStatus !== 200) {
      return route.fulfill({
        status: exchangeStatus,
        contentType: "application/json",
        body: JSON.stringify({ message: "Приглашение отозвано или недействительно" })
      });
    }
    participantSessionEstablished = true;
    return route.fulfill({
      status: 200,
      contentType: "application/json",
      headers: { "set-cookie": "congratis_session=test; Path=/; SameSite=Lax" },
      body: JSON.stringify(participant)
    });
  });
  await page.route("**/api/campaign", route =>
    route.fulfill({
      status: 200,
      contentType: "application/json",
      body: JSON.stringify({ phase: "presentation", participant_count: participantCount, submitted_count: 0, campaign_name: "Зимняя кампания" })
    })
  );
  await page.route("**/api/greetings", route => {
    if (route.request().method() === "GET") {
      return route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify(presentationResponse([])) });
    }
    return route.continue();
  });
  await page.route("**/api/events", route =>
    route.fulfill({ status: 200, contentType: "text/event-stream", body: "retry: 60000\n: connected\n\n" })
  );
}


test("holiday bootstrap fades into the app without replacing the snowy page background", async ({ page }) => {
  await page.goto("/");
  await expect(page.locator("body")).toHaveClass(/app-ready/);
  await expect(page.locator("#boot-screen")).toHaveClass(/is-ready/);
  await expect.poll(() => page.locator("#app").evaluate(element => getComputedStyle(element).opacity)).toBe("1");
  await expect(page.locator("#boot-screen")).toHaveCSS("visibility", "hidden");
});

test("writing phase shows the participant's own greeting without the team feed or presentation controls", async ({ page }) => {
  await mockParticipantSession(page);
  await page.route("**/api/campaign", route => route.fulfill({
    status: 200,
    contentType: "application/json",
    body: JSON.stringify({ phase: "writing", participant_count: 20, submitted_count: 7, campaign_name: "Зимняя кампания" })
  }));
  await page.route("**/api/greetings", route => route.fulfill({
    status: 200,
    contentType: "application/json",
    body: JSON.stringify(writingResponse([{
      id: "own-greeting",
      ornament_number: 1,
      is_mine: true,
      message: "Пусть новый год принесёт радость!",
      author: {
        display_name: "Иван Иванов",
        surname: "Иванов",
        first_name: "Иван",
        avatar_url: "/avatars/ivan.jpg"
      }
    }]))
  }));

  await page.goto("/#invite=valid-invite-token");
  await page.getByTestId("activate-invitation").click();

  await expect(page.locator("main[data-phase=writing]")).toBeVisible();
  await expect(page.locator("[data-testid=writing-panel]")).toBeVisible();
  await expect(page.locator("[data-testid=writing-greeting]")).not.toContainText("Пусть новый год принесёт радость!");
  await expect(page.locator("[data-testid=writing-greeting] [data-testid=participant-avatar]")).toHaveAttribute("src", "/avatars/ivan.jpg");
  const ownCard = page.locator("[data-testid=writing-greeting]");
  await expect(ownCard.getByTestId("writing-greeting-label")).toHaveText("Моё пожелание");
  const [ownAvatarBox, ownCardBox] = await Promise.all([
    ownCard.locator("[data-testid=participant-avatar]").boundingBox(),
    ownCard.boundingBox()
  ]);
  // Рамка 1px + padding 10px: `margin: auto` сдвинул бы аватар к центру карточки.
  expect(ownAvatarBox.x - ownCardBox.x).toBeLessThanOrEqual(24);
  const onlinePill = page.getByLabel("Участников онлайн");
  await expect(onlinePill).toBeVisible();
  const textOffset = await onlinePill.evaluate(element => {
    const range = document.createRange();
    range.selectNodeContents(element);
    const text = range.getBoundingClientRect();
    const pill = element.getBoundingClientRect();
    return Math.abs((text.top + text.bottom) / 2 - (pill.top + pill.bottom) / 2);
  });
  expect(textOffset).toBeLessThanOrEqual(1.5);
  const viewGreeting = page.getByTestId("writing-view-greeting");
  await expect(viewGreeting).toHaveAttribute("aria-label", "Посмотреть своё поздравление");
  await expect(viewGreeting.locator("svg[data-icon=eye]")).toBeVisible();
  await expect(page.getByLabel("Поздравления команды")).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Презентация" })).toHaveCount(0);
  await expect(page.locator("[data-testid=writing-progress]")).toContainText("7 из 20");

  // Единственное (своё) поздравление: листать некуда, навигации и счётчика нет.
  await viewGreeting.click();
  const ownDialog = page.locator("#greeting-dialog");
  await expect(ownDialog.getByTestId("greeting-message")).toHaveText("Пусть новый год принесёт радость!");
  await expect(ownDialog.getByRole("button", { name: "Предыдущее поздравление" })).toHaveCount(0);
  await expect(ownDialog.getByRole("button", { name: "Следующее поздравление" })).toHaveCount(0);
  await expect(ownDialog.getByText(/Поздравление \d+ из \d+/)).toHaveCount(0);
  await expect(ownDialog.getByRole("button", { name: "Вернуться к ёлке" })).toBeVisible();
});

test("own greeting dialog scrolls only the message, not the whole window", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 700 });
  await mockParticipantSession(page);
  await page.route("**/api/campaign", route => route.fulfill({
    status: 200,
    contentType: "application/json",
    body: JSON.stringify({ phase: "writing", participant_count: 20, submitted_count: 7, campaign_name: "Зимняя кампания" })
  }));
  const longMessage = Array.from({ length: 60 }, (_, index) => `Строка пожелания ${index + 1}`).join("\n");
  await page.route("**/api/greetings", route => route.fulfill({
    status: 200,
    contentType: "application/json",
    body: JSON.stringify(writingResponse([{
      id: "own-greeting",
      ornament_number: 1,
      is_mine: true,
      message: longMessage,
      author: { display_name: "Иван Иванов", surname: "Иванов", first_name: "Иван", avatar_url: null }
    }]))
  }));

  await page.goto("/#invite=valid-invite-token");
  await page.getByTestId("activate-invitation").click();
  await page.getByTestId("writing-view-greeting").click();

  const box = page.locator("#greeting-dialog > section");
  const message = page.getByTestId("greeting-message");
  await expect(message).toBeVisible();
  // Окно целиком не скроллится, а текст скроллится внутри себя.
  expect(await box.evaluate(element => element.scrollHeight - element.clientHeight)).toBeLessThanOrEqual(1);
  expect(await message.evaluate(element => element.scrollHeight - element.clientHeight)).toBeGreaterThan(0);
  await expect(page.getByRole("button", { name: "Вернуться к ёлке" })).toBeInViewport();
});

test("writing phase lets a participant open the greeting form while their ornament is empty", async ({ page }) => {
  await mockParticipantSession(page);
  await page.route("**/api/campaign", route => route.fulfill({
    status: 200,
    contentType: "application/json",
    body: JSON.stringify({ phase: "writing", participant_count: 20, submitted_count: 0, campaign_name: "Зимняя кампания" })
  }));
  await page.route("**/api/greetings", route => route.fulfill({
    status: 200,
    contentType: "application/json",
    body: JSON.stringify(writingResponse([]))
  }));

  await page.goto("/#invite=valid-invite-token");
  await page.getByTestId("activate-invitation").click();

  await expect(page.locator("[data-testid=writing-empty]")).toBeVisible();
  await page.getByRole("button", { name: "Написать поздравление" }).click();
  await expect(page.getByRole("dialog", { name: "Добавь своё пожелание" })).toBeVisible();
});


test("writing submission refreshes the private greeting and campaign-wide progress", async ({ page }) => {
  await mockParticipantSession(page);
  let submitted = false;
  await page.route("**/api/campaign", route => route.fulfill({
    status: 200,
    contentType: "application/json",
    body: JSON.stringify({
      phase: "writing",
      participant_count: 20,
      submitted_count: submitted ? 1 : 0,
      campaign_name: "Зимняя кампания"
    })
  }));
  await page.route("**/api/greetings", route => {
    if (route.request().method() === "GET") {
      return route.fulfill({
        status: 200,
        contentType: "application/json",
        body: JSON.stringify(writingResponse(submitted ? [{
          id: "own-greeting",
          ornament_number: 1,
          is_mine: true,
          message: "Счастья и добра в новом году!"
        }] : []))
      });
    }
    submitted = true;
    return route.fulfill({
      status: 201,
      contentType: "application/json",
      body: JSON.stringify({ message: "Поздравление сохранено", ornament_number: 1 })
    });
  });

  await page.goto("/#invite=valid-invite-token");
  await page.getByTestId("activate-invitation").click();
  await page.getByRole("button", { name: "Написать поздравление" }).click();
  const dialog = page.getByRole("dialog", { name: "Добавь своё пожелание" });
  await dialog.getByRole("textbox", { name: "Фамилия", exact: true }).fill("Иванов");
  await dialog.getByRole("textbox", { name: "Имя", exact: true }).fill("Иван");
  await dialog.getByRole("textbox", { name: "Твоё поздравление", exact: true }).fill("Счастья и добра в новом году!");
  await dialog.getByRole("button", { name: "Опубликовать" }).click();

  await expect(dialog).toHaveCount(0);
  const ownGreeting = page.locator("[data-testid=writing-greeting]");
  await expect(ownGreeting).not.toContainText("Счастья и добра в новом году!");
  await ownGreeting.getByTestId("writing-view-greeting").click();
  await expect(page.getByText("Счастья и добра в новом году!", { exact: true })).toBeVisible();
  await expect(page.locator("[data-testid=writing-progress]")).toContainText("1 из 20");
});


test("voting phase shows anonymous cards without roster, author, avatar, or result data", async ({ page }) => {
  await mockParticipantSession(page);
  await page.route("**/api/campaign", route => route.fulfill({
    status: 200,
    contentType: "application/json",
    body: JSON.stringify({ phase: "voting", participant_count: 20, submitted_count: 4, campaign_name: "Зимняя кампания" })
  }));
  await page.route("**/api/greetings", route => route.fulfill({
    status: 200,
    contentType: "application/json",
    body: JSON.stringify(votingResponse([
      { id: "10000000-0000-4000-8000-000000000002", ornament_number: 1, message: "Мира и добра! Пусть каждый новый день приносит радость, вдохновение и множество счастливых встреч!", is_mine: false, liked_by_me: false, can_like: true },
      { id: "10000000-0000-4000-8000-000000000003", ornament_number: 2, message: "Больше радостных встреч!", is_mine: false, liked_by_me: false, can_like: true },
      { id: "10000000-0000-4000-8000-000000000001", ornament_number: 3, message: "Пусть сбудутся мечты!", is_mine: true, liked_by_me: false, can_like: false },
      { id: "10000000-0000-4000-8000-000000000004", ornament_number: 4, message: "Здоровья всей семье!", is_mine: false, liked_by_me: false, can_like: true }
    ]))
  }));

  await page.route("**/api/activity", route => route.fulfill({
    status: 200,
    contentType: "application/json",
    body: JSON.stringify(activityResponse([
      { participant_number: 7, ornament_number: 7, display_name: "Иван Иванов", surname: "Иванов", first_name: "Иван" },
      { participant_number: 12, ornament_number: 12, display_name: "Мария Иванова", surname: "Иванова", first_name: "Мария" },
      { participant_number: 16, ornament_number: 16, display_name: "Пётр Петров", surname: "Петров", first_name: "Пётр" }
    ], 4))
  }));

  const privateEndpoints = [];
  page.on("request", request => {
    if (/\/api\/(roster|results|leaderboard)/.test(request.url())) privateEndpoints.push(request.url());
  });
  await page.goto("/#invite=valid-invite-token");
  await page.getByTestId("activate-invitation").click();

  await expect(page.locator("main[data-phase=voting]")).toBeVisible();
  await expect(page.locator("[data-testid=voting-panel]")).toBeVisible();
  await expect(page.getByTestId("activity-feed")).toHaveCount(0);
  const fullVotingMessage = page.locator('[data-testid="voting-card"]').filter({ hasText: "Мира и добра! Пусть каждый новый день приносит радость, вдохновение и множество счастливых встреч!" }).locator("span").first();
  await expect(fullVotingMessage).toHaveText("Мира и добра! Пусть каждый новый день приносит радость, вдохновение и множество счастливых встреч!");
  await expect.poll(() => fullVotingMessage.evaluate(element => getComputedStyle(element).webkitLineClamp)).toBe("none");

  await expect(page.locator("[data-testid=voting-card]")).toHaveCount(4);
  await expect(page.locator("[data-testid=voting-card][data-own=true]")).toContainText("Пусть сбудутся мечты!");
  await expect(page.locator("[data-testid=ornament-1]")).toHaveAttribute("aria-label", "Ваш шар номер 1");
  // Tree positions come from the anonymous Voting projection, never from roster activity numbers.
  for (const [number, message] of [
    [1, "Пусть сбудутся мечты!"],
    [2, "Мира и добра! Пусть каждый новый день приносит радость, вдохновение и множество счастливых встреч!"],
    [3, "Больше радостных встреч!"],
    [4, "Здоровья всей семье!"]
  ]) {
    const ornament = page.locator(`[data-testid=ornament-${number}]`);
    await expect(ornament).toHaveAttribute("data-filled", "true");
    await ornament.click();
    const dialog = page.locator("#greeting-dialog");
    await expect(dialog).toBeVisible();
    await expect(dialog.getByTestId("greeting-message")).toHaveText(message);
    await dialog.getByRole("button", { name: "Вернуться к ёлке" }).click();
    await expect(dialog).toHaveCount(0);
  }
  await expect(page.locator("[data-testid=voting-card] img")).toHaveCount(0);
  await expect(page.getByLabel("Поздравления команды")).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Презентация" })).toHaveCount(0);
  await expect(page.getByLabel("Участников онлайн")).toHaveCount(0);
  await expect(page.locator("[data-testid=voting-budget]")).toContainText("Использовано лайков: 0 из 3. Осталось: 3");
  expect(privateEndpoints).toEqual([]);
});


test("phase_changed realtime event switches the participant through all three phases", async ({ page }) => {
  await mockEventSource(page);
  await mockParticipantSession(page);
  let phase = "writing";
  await page.route("**/api/campaign", route => route.fulfill({
    status: 200,
    contentType: "application/json",
    body: JSON.stringify({ phase, participant_count: 20, submitted_count: 3, campaign_name: "Зимняя кампания" })
  }));
  await page.route("**/api/greetings", route => route.fulfill({
    status: 200,
    contentType: "application/json",
    body: JSON.stringify(phase === "writing"
      ? writingResponse([])
      : phase === "voting"
        ? votingResponse([
          { id: "30000000-0000-4000-8000-000000000001", ornament_number: 1, message: "Мира и добра!", is_mine: false, liked_by_me: false, can_like: true },
          { id: "30000000-0000-4000-8000-000000000002", ornament_number: 2, message: "Счастья!", is_mine: true, liked_by_me: false, can_like: false },
          { id: "30000000-0000-4000-8000-000000000003", ornament_number: 3, message: "Радости!", is_mine: false, liked_by_me: false, can_like: true }
        ])
        : presentationResponse([
          { ornament_number: 1, display_name: "Анна", message: "Мира и добра!", like_count: 2 },
          { ornament_number: 2, display_name: "Борис", message: "Счастья!", like_count: 1 }
        ]))
  }));

  await page.goto("/#invite=valid-invite-token");
  await page.getByTestId("activate-invitation").click();
  await expect(page.locator("[data-testid=writing-panel]")).toBeVisible();
  // The participant screen mounts before initial data loading has connected SSE.
  // Wait for the real handler registration so the mock cannot drop this event.
  await page.waitForFunction(() => window.__hasCongratisEventListener("phase_changed"));
  phase = "voting";
  await page.evaluate(() => window.__emitCongratisEvent("phase_changed"));

  await expect(page.locator("main[data-phase=voting]")).toBeVisible();
  await expect(page.locator("[data-testid=voting-panel]")).toBeVisible();
  await expect(page.locator("[data-testid=writing-panel]")).toHaveCount(0);

  phase = "presentation";
  await page.evaluate(() => window.__emitCongratisEvent("phase_changed"));
  await expect(page.locator("main[data-phase=presentation]")).toBeVisible();
  await expect(page.locator("[data-testid=presentation-panel]")).toBeVisible();
  await expect(page.locator("[data-testid=voting-panel]")).toHaveCount(0);
  await expect(page.locator("[data-testid=presentation-ready-count]")).toContainText("2 поздравлений");
});

test("voting enforces the personal like budget and still allows unliking", async ({ page }) => {
  await mockParticipantSession(page);
  await page.route("**/api/campaign", route => route.fulfill({
    status: 200,
    contentType: "application/json",
    body: JSON.stringify({ phase: "voting", participant_count: 20, submitted_count: 4, campaign_name: "Зимняя кампания" })
  }));
  await page.route("**/api/greetings", route => route.fulfill({
    status: 200,
    contentType: "application/json",
    body: JSON.stringify(votingResponse([
      { id: "20000000-0000-4000-8000-000000000001", ornament_number: 1, message: "Моё пожелание", is_mine: true, liked_by_me: false, can_like: false },
      { id: "20000000-0000-4000-8000-000000000002", ornament_number: 2, message: "Первое", is_mine: false, liked_by_me: true, can_like: true },
      { id: "20000000-0000-4000-8000-000000000003", ornament_number: 3, message: "Второе", is_mine: false, liked_by_me: true, can_like: true },
      { id: "20000000-0000-4000-8000-000000000004", ornament_number: 4, message: "Третье", is_mine: false, liked_by_me: true, can_like: true },
      { id: "20000000-0000-4000-8000-000000000005", ornament_number: 5, message: "Четвёртое", is_mine: false, liked_by_me: true, can_like: true },
      { id: "20000000-0000-4000-8000-000000000006", ornament_number: 6, message: "Пятое", is_mine: false, liked_by_me: false, can_like: true },
      { id: "20000000-0000-4000-8000-000000000007", ornament_number: 7, message: "Шестое", is_mine: false, liked_by_me: false, can_like: true }
    ]))
  }));

  const likeRequests = [];
  let nextLiked = true;
  await page.route("**/api/greetings/*/like", route => {
    likeRequests.push({ method: route.request().method(), url: route.request().url() });
    const liked = nextLiked;
    nextLiked = !nextLiked;
    return route.fulfill({
      status: 200,
      contentType: "application/json",
      body: JSON.stringify({ liked })
    });
  });
  await page.goto("/#invite=valid-invite-token");
  await page.getByTestId("activate-invitation").click();

  const cards = page.locator("[data-testid=voting-card]");
  const ownHeart = cards.nth(0).getByTestId("voting-like");
  await expect(ownHeart).toHaveCount(0);
  await expect(page.locator("[data-testid=voting-budget]")).toContainText("Использовано лайков: 4 из 5. Осталось: 1");

  const fifthHeart = cards.nth(5).getByTestId("voting-like");
  await expect(fifthHeart).toBeEnabled();
  await fifthHeart.click();
  await expect(page.locator("[data-testid=voting-budget]")).toContainText("Использовано лайков: 5 из 5. Осталось: 0");
  await expect(cards.nth(6).getByTestId("voting-like")).toBeDisabled();

  const firstLikedHeart = cards.nth(1).getByTestId("voting-like");
  await expect(firstLikedHeart).toBeEnabled();
  const heartSvg = firstLikedHeart.locator("svg");
  await expect(heartSvg).toBeVisible();
  await expect(heartSvg).toHaveJSProperty("namespaceURI", "http://www.w3.org/2000/svg");
  await expect.poll(() => heartSvg.evaluate(svg => {
    const { width, height } = svg.getBoundingClientRect();
    return width > 0 && height > 0;
  })).toBe(true);
  await firstLikedHeart.click();
  await expect(page.locator("[data-testid=voting-budget]")).toContainText("Использовано лайков: 4 из 5. Осталось: 1");
  expect(likeRequests).toHaveLength(2);
  expect(likeRequests[0].method).toBe("POST");
  expect(likeRequests[0].url).toContain("20000000-0000-4000-8000-000000000006");
  expect(likeRequests[1].method).toBe("POST");
  expect(likeRequests[1].url).toContain("20000000-0000-4000-8000-000000000002");
});

test("successful invite exchange opens the tree and clears the token from the address", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await mockParticipantSession(page);
  await page.goto("/#invite=valid-invite-token");
  await page.getByTestId("activate-invitation").click();

  await expect(page.locator("[data-testid=scene]")).toBeVisible();
  await expect(page.getByText("Зимняя кампания", { exact: true })).toBeVisible();
  await expect(page.getByText("Твой шар №1")).toBeVisible();
  await expect(page.locator("[data-testid^=ornament-]")).toHaveCount(20);
  await expect.poll(() => page.evaluate(() => location.hash)).toBe("");
  await page.screenshot({ path: test.info().outputPath("participant-desktop.png"), fullPage: true });
});

test("campaign size from the backend controls the number of ornaments", async ({ page }) => {
  await mockParticipantSession(page, { participantCount: 35 });
  await page.goto("/#invite=valid-invite-token");
  await page.getByTestId("activate-invitation").click();

  await expect(page.locator("[data-testid=scene]")).toBeVisible();
  await expect(page.locator("[data-testid^=ornament-]")).toHaveCount(35);
  await expect(page.locator("[data-testid^=ornament-][data-dense=true]")).toHaveCount(35);
});

for (const participantCount of [1, 2, 20, 35]) {
  test(`campaign layout supports ${participantCount} participants on mobile and desktop`, async ({ page }) => {
    for (const viewport of [{ width: 375, height: 812 }, { width: 1440, height: 900 }]) {
      await page.setViewportSize(viewport);
      await mockParticipantSession(page, { participantCount });
      await page.goto("/#invite=valid-invite-token");
  await page.getByTestId("activate-invitation").click();

      const ornaments = page.locator("[data-testid^=ornament-]");
      await expect(ornaments).toHaveCount(participantCount);
      await expect(ornaments.first()).toHaveAttribute("aria-label", "Ваш шар номер 1");
      await expect(ornaments.last()).toHaveAttribute("aria-label", participantCount === 1 ? "Ваш шар номер 1" : `Пустое место номер ${participantCount}`);

      const layout = await page.evaluate(() => {
        const frame = document.querySelector("[data-testid=scene]").getBoundingClientRect();
        const items = [...document.querySelectorAll("[data-testid^=ornament-]")].map(item => item.getBoundingClientRect());
        return {
          viewportWidth: window.innerWidth,
          documentWidth: document.documentElement.scrollWidth,
          frameLeft: frame.left,
          frameRight: frame.right,
          frameTop: frame.top,
          frameBottom: frame.bottom,
          ornaments: items.map(rect => ({ left: rect.left, right: rect.right, top: rect.top, bottom: rect.bottom }))
        };
      });

      expect(layout.documentWidth).toBeLessThanOrEqual(layout.viewportWidth);
      for (const item of layout.ornaments) {
        expect(item.left).toBeGreaterThanOrEqual(layout.frameLeft - 1);
        expect(item.right).toBeLessThanOrEqual(layout.frameRight + 1);
        expect(item.top).toBeGreaterThanOrEqual(layout.frameTop - 1);
        expect(item.bottom).toBeLessThanOrEqual(layout.frameBottom + 1);
      }
      await page.unrouteAll({ behavior: "wait" });
    }
  });
}

test("ornaments are keyboard-operable and expose an accessible focus target", async ({ page }) => {
  await mockParticipantSession(page);
  // This interaction is valid only during Writing; the shared participant fixture defaults to Presentation.
  await page.route("**/api/campaign", route => route.fulfill({
    status: 200,
    contentType: "application/json",
    body: JSON.stringify({ phase: "writing", participant_count: 20, submitted_count: 0, campaign_name: "Зимняя кампания" })
  }));
  await page.route("**/api/greetings", route => route.fulfill({
    status: 200,
    contentType: "application/json",
    body: JSON.stringify(writingResponse([]))
  }));
  await page.goto("/#invite=valid-invite-token");
  await page.getByTestId("activate-invitation").click();

  const ownOrnament = page.locator("[data-testid=ornament-1]");
  await expect(ownOrnament).toBeVisible();
  await ownOrnament.focus();
  await expect(ownOrnament).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(page.getByRole("heading", { name: "Добавь своё пожелание" })).toBeVisible();
});


test("a participant can exchange the same personal invitation again", async ({ page }) => {
  // Keep the SSE connection open and make /api/me reflect the cookie after each exchange.
  await mockEventSource(page);
  await mockParticipantSession(page, { meUser: participant });
  let exchanges = 0;
  await page.route("**/api/auth/participant/exchange", route => {
    exchanges += 1;
    return route.fulfill({
      status: 200,
      contentType: "application/json",
      headers: { "set-cookie": `congratis_session=device-${exchanges}; Path=/; SameSite=Lax` },
      body: JSON.stringify(participant)
    });
  });

  await page.goto("/#invite=reusable-personal-token");
  await page.getByTestId("activate-invitation").click();
  await expect(page.locator("[data-testid=scene]")).toBeVisible();
  await expect.poll(() => exchanges).toBe(1);

  await page.goto("/#invite=reusable-personal-token");
  await page.getByTestId("activate-invitation").click();
  await expect(page.locator("[data-testid=scene]")).toBeVisible();
  await expect.poll(() => exchanges).toBe(2);
});

test("a device with a rotated participant session returns to anonymous after the SSE probe", async ({ page }) => {
  await mockEventSource(page);
  await mockParticipantSession(page);
  let invitationExchanged = false;
  // Initial restore is anonymous; only the post-exchange SSE probe represents rotation.
  await page.route("**/api/auth/participant/exchange", route => {
    invitationExchanged = true;
    return route.fulfill({
      status: 200,
      contentType: "application/json",
      headers: { "set-cookie": "congratis_session=rotated-test; Path=/; SameSite=Lax" },
      body: JSON.stringify(participant)
    });
  });
  await page.route("**/api/me", route => route.fulfill({
    status: 401,
    contentType: "application/json",
    body: JSON.stringify(invitationExchanged
      ? { code: "SESSION_REVOKED", message: "Текст причины отзыва сессии может измениться." }
      : { message: "Требуется авторизация" })
  }));
  await page.goto("/#invite=reusable-personal-token");
  await page.getByTestId("activate-invitation").click();
  await expect(page.locator("[data-testid=scene]")).toBeVisible();
  // Wait until connect_events has attached its listener; scene rendering precedes SSE setup.
  await page.waitForFunction(() => window.__congratisErrorListenerReady === true);
  // Trigger the reconnect probe only after invitation exchange has installed the session.
  await page.evaluate(() => window.__emitCongratisEvent("error"));
  await expect(page.locator("[data-testid=scene]")).toHaveCount(0);
  await expect(page.getByRole("textbox", { name: "Ссылка или код приглашения" })).toBeVisible();
});

test("failed invalid invite keeps the token available for retry", async ({ page }) => {
  await mockParticipantSession(page, { exchangeStatus: 409 });
  await page.goto("/#invite=one-time-token");
  await page.getByTestId("activate-invitation").click();

  await expect(page.getByText(/Не удалось войти по приглашению/)).toBeVisible();
  await expect(page.getByText("Приглашение отозвано или недействительно")).toBeVisible();
  await expect(page.locator("body")).not.toContainText('{"message":');
  await expect.poll(() => page.evaluate(() => location.hash)).toBe("#invite=one-time-token");
  await expect(page.getByTestId("activate-invitation")).toBeVisible();
});

test("non-JSON API errors are replaced with a safe server message", async ({ page }) => {
  await mockParticipantSession(page);
  await page.route("**/api/auth/participant/exchange", route =>
    route.fulfill({
      status: 502,
      contentType: "text/html",
      body: "<html>upstream prematurely closed connection</html>"
    })
  );

  await page.goto("/#invite=one-time-token");
  await page.getByTestId("activate-invitation").click();

  await expect(page.getByText(/Не удалось войти по приглашению/)).toBeVisible();
  await expect(page.getByText("Сервер временно недоступен. Попробуйте позже.")).toBeVisible();
  await expect(page.locator("body")).not.toContainText("upstream prematurely closed connection");
});

test("network failures show a user-friendly API message", async ({ page }) => {
  await mockParticipantSession(page);
  await page.route("**/api/auth/participant/exchange", route => route.abort());

  await page.goto("/#invite=one-time-token");
  await page.getByTestId("activate-invitation").click();

  await expect(page.getByText(/Не удалось войти по приглашению/)).toBeVisible();
  await expect(page.getByText(/Не удалось связаться с сервером/)).toBeVisible();
});

test("failed invite exchange preserves an existing cookie session and invitation for retry", async ({ page }) => {
  await mockParticipantSession(page, { exchangeStatus: 409, meUser: participant });
  await page.goto("/#invite=one-time-token");
  await page.getByTestId("activate-invitation").click();

  await expect(page.getByText(/Не удалось войти по приглашению/)).toBeVisible();
  await expect(page.getByTestId("activate-invitation")).toBeVisible();
  await expect.poll(() => page.evaluate(() => location.hash)).toBe("#invite=one-time-token");
});

test("participant draft is restored from local storage and updated while typing", async ({ page }) => {
  await page.addInitScript(() => {
    localStorage.setItem("congratis:draft:1", JSON.stringify({
      surname: "Иванова",
      first_name: "Мария",
      message: "Пусть новый год принесёт радость!"
    }));
  });
  await mockParticipantSession(page);
  // Opening an empty ornament for drafting is a Writing-phase interaction.
  await page.route("**/api/campaign", route => route.fulfill({
    status: 200,
    contentType: "application/json",
    body: JSON.stringify({ phase: "writing", participant_count: 20, submitted_count: 0, campaign_name: "Зимняя кампания" })
  }));
  await page.route("**/api/greetings", route => route.fulfill({
    status: 200,
    contentType: "application/json",
    body: JSON.stringify(writingResponse([]))
  }));
  await page.goto("/#invite=valid-invite-token");
  await page.getByTestId("activate-invitation").click();
  await expect(page.locator("[data-testid=scene]")).toBeVisible();
  await page.locator("[data-testid=ornament-1]").click();

  const surname = page.getByRole("textbox", { name: "Фамилия", exact: true });
  const firstName = page.getByRole("textbox", { name: "Имя", exact: true });
  const message = page.getByRole("textbox", { name: "Твоё поздравление", exact: true });
  await expect(surname).toHaveValue("Иванова");
  await expect(firstName).toHaveValue("Мария");
  await expect(message).toHaveValue("Пусть новый год принесёт радость!");

  await surname.fill("Петров");
  await firstName.fill("Иван");
  await message.fill("Здоровья и исполнения желаний!");
  const draft = await page.evaluate(() => JSON.parse(localStorage.getItem("congratis:draft:1")));
  expect(draft).toEqual({
    surname: "Петров",
    first_name: "Иван",
    message: "Здоровья и исполнения желаний!"
  });
});


test("submission dialog traps keyboard focus and restores it without discarding the draft", async ({ page }) => {
  await mockParticipantSession(page);
  await page.route("**/api/campaign", route => route.fulfill({
    status: 200,
    contentType: "application/json",
    body: JSON.stringify({ phase: "writing", participant_count: 20, submitted_count: 0, campaign_name: "Зимняя кампания" })
  }));
  await page.route("**/api/greetings", route => route.fulfill({
    status: 200,
    contentType: "application/json",
    body: JSON.stringify(writingResponse([]))
  }));
  await page.goto("/#invite=valid-invite-token");
  await page.getByTestId("activate-invitation").click();
  await expect(page.locator("[data-testid=scene]")).toBeVisible();

  const ornament = page.locator("[data-testid=ornament-1]");
  await ornament.click();
  let dialog = page.getByRole("dialog", { name: "Добавь своё пожелание" });
  await expect(dialog).toBeVisible();
  const message = dialog.getByRole("textbox", { name: "Твоё поздравление", exact: true });
  await message.fill("П".repeat(500));
  await expect(dialog.locator("section")).toHaveCSS("overflow-y", "hidden");
  await expect.poll(() => message.evaluate(element => element.scrollHeight > element.clientHeight)).toBe(true);
  await expect(message).toHaveCSS("overflow-y", "auto");

  const close = dialog.getByRole("button", { name: "Закрыть форму поздравления" });
  const submit = dialog.getByRole("button", { name: "Опубликовать" });
  await expect.poll(() => dialog.evaluate(element => element.contains(document.activeElement))).toBe(true);
  await close.focus();
  await page.keyboard.press("Shift+Tab");
  await expect(submit).toBeFocused();
  await page.keyboard.press("Tab");
  await expect(close).toBeFocused();

  await dialog.getByRole("textbox", { name: "Фамилия", exact: true }).fill("Иванов");
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);
  await expect(ornament).toBeFocused();
  await expect.poll(() => page.evaluate(() => localStorage.getItem("congratis:draft:1")))
    .toContain("Иванов");

  await ornament.click();
  dialog = page.getByRole("dialog", { name: "Добавь своё пожелание" });
  await expect(dialog.getByRole("textbox", { name: "Фамилия", exact: true })).toHaveValue("Иванов");
  await dialog.getByRole("button", { name: "Закрыть форму поздравления" }).click();
  await expect(dialog).toHaveCount(0);
  await expect(ornament).toBeFocused();
});

test("dialog focus falls back to the owning screen when its trigger is removed", async ({ page }) => {
  await mockParticipantSession(page);
  await page.route("**/api/campaign", route => route.fulfill({
    status: 200,
    contentType: "application/json",
    body: JSON.stringify({ phase: "writing", participant_count: 20, submitted_count: 0, campaign_name: "Зимняя кампания" })
  }));
  await page.route("**/api/greetings", route => route.fulfill({
    status: 200,
    contentType: "application/json",
    body: JSON.stringify(writingResponse([]))
  }));
  await page.goto("/#invite=valid-invite-token");
  await page.getByTestId("activate-invitation").click();
  await expect(page.locator("[data-testid=scene]")).toBeVisible();

  const ornament = page.locator("[data-testid=ornament-1]");
  await ornament.click();
  const dialog = page.getByRole("dialog", { name: "Добавь своё пожелание" });
  await expect(dialog).toBeVisible();

  // Simulate the originating control disappearing while the independent dialog stays mounted.
  await ornament.evaluate(element => element.remove());
  await dialog.getByRole("button", { name: "Закрыть форму поздравления" }).click();

  await expect(dialog).toHaveCount(0);
  await expect(page.locator("main")).toBeFocused();
});

test("participant can submit a greeting only once even after a rapid double click", async ({ page }) => {
  await mockParticipantSession(page);
  await page.route("**/api/campaign", route => route.fulfill({
    status: 200,
    contentType: "application/json",
    body: JSON.stringify({ phase: "writing", participant_count: 20, submitted_count: 0, campaign_name: "Зимняя кампания" })
  }));
  let submissions = 0;

  await page.route("**/api/greetings", async route => {
    if (route.request().method() === "GET") {
      return route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify(writingResponse([])) });
    }
    submissions += 1;
    await new Promise(resolve => setTimeout(resolve, 350));
    return route.fulfill({
      status: 201,
      contentType: "application/json",
      body: JSON.stringify({ message: "Поздравление сохранено", ornament_number: 1 })
    });
  });

  await page.goto("/#invite=valid-invite-token");
  await page.getByTestId("activate-invitation").click();
  await expect(page.locator("[data-testid=scene]")).toBeVisible();
  await page.locator("[data-testid=ornament-1]").click();
  await expect(page.getByRole("heading", { name: "Добавь своё пожелание" })).toBeVisible();

  await page.getByRole("textbox", { name: "Фамилия", exact: true }).fill("Смирнов");
  await page.getByRole("textbox", { name: "Имя", exact: true }).fill("Алексей");
  await page.getByRole("textbox", { name: "Твоё поздравление", exact: true }).fill("Счастья и добра в новом году!");
  const submit = page.getByRole("button", { name: "Опубликовать" });
  // Dispatch both click events in the same task: the first handler must synchronously
  // lock submission before a second event can start another request. A second Playwright
  // click() would wait for the intentionally disabled button and time out.
  await submit.evaluate(button => {
    const click = () => button.dispatchEvent(new MouseEvent("click", { bubbles: true }));
    click();
    click();
  });

  await expect(submit).toBeDisabled();
  await expect.poll(() => submissions).toBe(1);
});

test("participant can attach an optional image avatar to a greeting", async ({ page }) => {
  await mockParticipantSession(page);
  await page.route("**/api/campaign", route => route.fulfill({
    status: 200,
    contentType: "application/json",
    body: JSON.stringify({ phase: "writing", participant_count: 20, submitted_count: 0, campaign_name: "Зимняя кампания" })
  }));
  let submitted = null;
  await page.route("**/api/greetings", async route => {
    if (route.request().method() === "GET") {
      return route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify(writingResponse([])) });
    }
    submitted = route.request().postDataJSON();
    return route.fulfill({
      status: 201,
      contentType: "application/json",
      body: JSON.stringify({ message: "Поздравление сохранено", ornament_number: 1 })
    });
  });

  await page.goto("/#invite=valid-invite-token");
  await page.getByTestId("activate-invitation").click();
  await page.locator("[data-testid=ornament-1]").click();
  await page.getByRole("textbox", { name: "Фамилия", exact: true }).fill("Иванов");
  await page.getByRole("textbox", { name: "Имя", exact: true }).fill("Иван");
  await page.getByRole("textbox", { name: "Твоё поздравление", exact: true }).fill("Счастья!");
  await page.locator('input[type="file"]').setInputFiles({
    name: "avatar.png",
    mimeType: "image/png",
    buffer: Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADUlEQVR4nGP4z8AAAAMBAQDJ/pLvAAAAAElFTkSuQmCC", "base64")
  });
  await expect(page.getByRole("dialog").locator("[data-testid=status-note]")).toContainText("Фотография добавлена");
  await page.getByRole("button", { name: "Опубликовать" }).click();
  await expect.poll(() => submitted).not.toBeNull();
  expect(submitted.surname).toBe("Иванов");
  expect(submitted.first_name).toBe("Иван");
  expect(submitted.avatar_data_url).toMatch(/^data:image\/png;base64,/);
});

test("admin can reissue an invitation and select the resulting URL for copying", async ({ page }) => {
  await page.route("**/api/me", route =>
    route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify(admin) })
  );
  const participants = [{
    ornament_number: 1,
    activated: false,
    submitted: false,
    revoked: false,
    display_name: null,
    created_at: 0,
    used_at: null
  }];
  await page.route("**/api/admin/campaigns/legacy-default/participants", route =>
    route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify(participants) })
  );
  await page.route("**/api/admin/campaigns/legacy-default/links", route =>
    route.fulfill({
      status: 200,
      contentType: "application/json",
      body: JSON.stringify({
        phase: "writing",
        likes_limit: 5,
        items: [{
          ornament_number: 1, activated: false, submitted: false, revoked: false,
          surname: null, first_name: null, avatar_filename: null,
          created_at: 0, activated_at: null, entry_count: 0, last_entry_at: null,
          likes_given: 0, token: null
        }]
      })
    })
  );
  await page.route("**/api/admin/campaigns/legacy-default/invitations/1/reissue", route =>
    route.fulfill({
      status: 200,
      contentType: "application/json",
      body: JSON.stringify({ token: "fresh-token" })
    })
  );

  await page.goto("/#/admin");
  await expect(page.getByRole("heading", { name: "Системная кампания" })).toBeVisible();
  await page.getByRole("tab", { name: "Ссылки" }).click();
  await page.getByRole("button", { name: "Меню ссылки: слот 1" }).click();
  page.once("dialog", dialog => dialog.accept());
  await page.getByRole("menuitem", { name: "Перевыпустить ссылку" }).click();

  const invite = page.getByLabel("Ссылка для шара №1");
  await expect(invite).toHaveValue(/#invite=fresh-token$/);
  await invite.evaluate(element => element.click());
  await expect.poll(() => invite.evaluate(element => element.selectionEnd - element.selectionStart))
    .toBeGreaterThan(10);
});

test("admin can revoke an unused invitation and the participant list reflects the change", async ({ page }) => {
  await page.route("**/api/me", route =>
    route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify(admin) })
  );

  let revoked = false;
  await page.route("**/api/admin/campaigns/legacy-default/participants", route =>
    route.fulfill({
      status: 200,
      contentType: "application/json",
      body: JSON.stringify([{
        ornament_number: 1,
        activated: false,
        submitted: false,
        revoked,
        display_name: null,
        created_at: 0,
        used_at: null
      }])
    })
  );
  await page.route("**/api/admin/campaigns/legacy-default/invitations/1/revoke", async route => {
    expect(route.request().method()).toBe("POST");
    revoked = true;
    await route.fulfill({ status: 204 });
  });

  await page.goto("/#/admin");
  await expect(page.getByRole("heading", { name: "Системная кампания" })).toBeVisible();
  await page.getByRole("tab", { name: "Участники" }).click();
  await expect(page.getByText("Ссылка не открыта", { exact: true })).toBeVisible();

  await page.getByRole("button", { name: "Ещё" }).click();
  page.once("dialog", async dialog => {
    expect(dialog.type()).toBe("confirm");
    expect(dialog.message()).toContain("шара №1");
    await dialog.accept();
  });
  await page.getByRole("button", { name: "Отозвать" }).click();

  await expect(page.getByText("Отозвано", { exact: true })).toBeVisible();
  await expect(page.getByRole("button", { name: "Отозвать" })).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Перевыпустить ссылку" })).toHaveCount(0);
});


test("admin can cancel invitation revocation without changing its status", async ({ page }) => {
  await page.route("**/api/me", route =>
    route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify(admin) })
  );
  let revokeRequests = 0;
  await page.route("**/api/admin/campaigns/legacy-default/participants", route =>
    route.fulfill({
      status: 200,
      contentType: "application/json",
      body: JSON.stringify([{
        ornament_number: 1,
        activated: false,
        submitted: false,
        revoked: false,
        display_name: null,
        created_at: 0,
        used_at: null
      }])
    })
  );
  await page.route("**/api/admin/campaigns/legacy-default/invitations/1/revoke", async route => {
    revokeRequests += 1;
    await route.fulfill({ status: 204 });
  });

  await page.goto("/#/admin");
  await page.getByRole("tab", { name: "Участники" }).click();
  await expect(page.getByText("Ссылка не открыта", { exact: true })).toBeVisible();
  await page.getByRole("button", { name: "Ещё" }).click();
  page.once("dialog", async dialog => {
    expect(dialog.type()).toBe("confirm");
    await dialog.dismiss();
  });
  await page.getByRole("button", { name: "Отозвать" }).click();

  await expect(page.getByText("Ссылка не открыта", { exact: true })).toBeVisible();
  await expect(page.getByRole("button", { name: "Отозвать" })).toBeVisible();
  expect(revokeRequests).toBe(0);
});



test("mobile viewport keeps the tree and all ornaments inside the screen", async ({ page }) => {
  await page.setViewportSize({ width: 375, height: 812 });
  await mockParticipantSession(page);
  await page.goto("/#invite=valid-invite-token");
  await page.getByTestId("activate-invitation").click();

  await expect(page.locator("[data-testid=scene]")).toBeVisible();
  await expect(page.locator("[data-testid^=ornament-]")).toHaveCount(20);

  const layout = await page.evaluate(() => {
    const frame = document.querySelector("[data-testid=scene]").getBoundingClientRect();
    const ornaments = [...document.querySelectorAll("[data-testid^=ornament-]")].map(element => {
      const rect = element.getBoundingClientRect();
      return {
        left: rect.left,
        right: rect.right,
        top: rect.top,
        bottom: rect.bottom
      };
    });
    return {
      viewportWidth: window.innerWidth,
      documentWidth: document.documentElement.scrollWidth,
      frameLeft: frame.left,
      frameRight: frame.right,
      ornaments
    };
  });

  expect(layout.documentWidth).toBeLessThanOrEqual(layout.viewportWidth);
  for (const ornament of layout.ornaments) {
    expect(ornament.left).toBeGreaterThanOrEqual(layout.frameLeft - 1);
    expect(ornament.right).toBeLessThanOrEqual(layout.frameRight + 1);
  }
  await page.screenshot({ path: test.info().outputPath("participant-mobile.png"), fullPage: true });
});
test("participant receives a published greeting through the SSE stream", async ({ page }) => {
  await mockParticipantSession(page);
  let greetingReads = 0;
  await page.route("**/api/greetings", route => {
    greetingReads += 1;
    const greetings = greetingReads >= 2
      ? [{ ornament_number: 2, display_name: "Мария", message: "Счастья и радости!" }]
      : [];
    return route.fulfill({
      status: 200,
      contentType: "application/json",
      body: JSON.stringify(presentationResponse(greetings))
    });
  });
  await page.route("**/api/activity", route => {
    const submitted = greetingReads >= 2;
    return route.fulfill({
      status: 200,
      contentType: "application/json",
      body: JSON.stringify(activityResponse(
        submitted ? [{ ornament_number: 2, display_name: "Мария", surname: "Сидорова", first_name: "Мария" }] : [],
        submitted ? 1 : 0
      ))
    });
  });
  let campaignReads = 0;
  await page.route("**/api/campaign", route => {
    campaignReads += 1;
    return route.fulfill({
      status: 200,
      contentType: "application/json",
      body: JSON.stringify({ phase: "presentation", participant_count: 20, submitted_count: campaignReads > 1 ? 1 : 0 })
    });
  });
  await page.route("**/api/events", route =>
    route.fulfill({
      status: 200,
      contentType: "text/event-stream",
      headers: { "cache-control": "no-cache", connection: "keep-alive" },
      body: "retry: 60000\n\nevent: greeting_submitted\ndata: {}\n\n"
    })
  );

  await page.goto("/#invite=valid-invite-token");
  await page.getByTestId("activate-invitation").click();
  const ornament = page.locator("[data-testid=ornament-2]");
  await expect(ornament).toHaveAttribute("data-filled", "true");
  await expect(page.getByRole("progressbar", { name: "Опубликованные поздравления" })).toHaveAttribute("aria-valuenow", "1");
  await expect(page.locator("[data-testid=progress-count]")).toHaveText("1 из 20");
  await ornament.click();
  await expect(page.getByRole("heading", { name: "С теплом, Мария" })).toBeVisible();
  await expect(page.getByRole("dialog", { name: "С теплом, Мария" }).getByText("Счастья и радости!")).toBeVisible();
});

test("live activity shows author avatar, increments count, and fills the matching ornament without greeting text", async ({ page }) => {
  await mockParticipantSession(page);
  await page.route("**/api/greetings", route =>
    route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify(writingResponse([])) })
  );
  let activityReads = 0;
  await page.route("**/api/activity", route => {
    activityReads += 1;
    const submitted = activityReads >= 2;
    return route.fulfill({
      status: 200,
      contentType: "application/json",
      body: JSON.stringify({
        submitted_count: submitted ? 1 : 0,
        items: submitted ? [{
          participant_number: 2,
          author: {
            display_name: "Мария Иванова",
            surname: "Иванова",
            first_name: "Мария",
            avatar_url: "/avatars/maria.png"
          },
          submitted_at: 1796200000
        }] : []
      })
    });
  });
  await page.route("**/api/events", route => route.fulfill({
    status: 200,
    contentType: "text/event-stream",
    headers: { "cache-control": "no-cache", connection: "keep-alive" },
    body: "event: greeting_submitted\ndata: {}\n\n"
  }));

  await page.goto("/#invite=valid-invite-token");
  await page.getByTestId("activate-invitation").click();
  const activity = page.locator('[data-testid="activity-item"][data-ornament-number="2"]');
  await expect(activity).toBeVisible();
  await expect(activity).toContainText("Мария Иванова");
  await expect(activity).toContainText("отправил(-а) поздравление");
  await expect(activity.locator('[data-testid="participant-avatar"]')).toHaveAttribute("src", "/avatars/maria.png");
  const [activityAvatarBox, activityBox] = await Promise.all([
    activity.locator('[data-testid="participant-avatar"]').boundingBox(),
    activity.boundingBox()
  ]);
  expect(activityAvatarBox.x - activityBox.x).toBeLessThanOrEqual(24);
  await expect(page.locator('[data-testid="submitted-count"]')).toHaveText("1 / 20");
  await expect(page.locator('[data-testid="ornament-2"]')).toHaveAttribute("data-filled", "true");
  await expect(activity).not.toContainText("текст чужого поздравления");
});

test("SSE reconnect reconciles greetings and campaign progress after a dropped connection", async ({ page }) => {
  await mockParticipantSession(page);
  let eventConnections = 0;
  let greetingReads = 0;
  let campaignReads = 0;

  await page.route("**/api/greetings", route => {
    greetingReads += 1;
    const greetings = greetingReads >= 3
      ? [{ ornament_number: 2, display_name: "Мария", message: "Счастья и радости!" }]
      : [];
    return route.fulfill({
      status: 200,
      contentType: "application/json",
      body: JSON.stringify(presentationResponse(greetings))
    });
  });
  await page.route("**/api/activity", route => {
    const submitted = eventConnections >= 2;
    return route.fulfill({
      status: 200,
      contentType: "application/json",
      body: JSON.stringify(activityResponse(
        submitted ? [{ ornament_number: 2, display_name: "Мария", surname: "Сидорова", first_name: "Мария" }] : [],
        submitted ? 1 : 0
      ))
    });
  });
  await page.route("**/api/campaign", route => {
    campaignReads += 1;
    return route.fulfill({
      status: 200,
      contentType: "application/json",
      body: JSON.stringify({ phase: "presentation", participant_count: 20, submitted_count: campaignReads >= 3 ? 1 : 0 })
    });
  });
  await page.route("**/api/events", route => {
    eventConnections += 1;
    const retryDelay = eventConnections === 1 ? 100 : 60000;
    return route.fulfill({
      status: 200,
      contentType: "text/event-stream",
      headers: { "cache-control": "no-cache" },
      body: `retry: ${retryDelay}\n\n`
    });
  });

  await page.goto("/#invite=valid-invite-token");
  await page.getByTestId("activate-invitation").click();
  await expect(page.locator("[data-testid=scene]")).toBeVisible();
  await expect.poll(() => eventConnections).toBeGreaterThanOrEqual(2);

  const ornament = page.locator("[data-testid=ornament-2]");
  await expect(ornament).toHaveAttribute("data-filled", "true");
  await expect(page.getByRole("progressbar", { name: "Опубликованные поздравления" }))
    .toHaveAttribute("aria-valuenow", "1");
  await expect(page.locator("[data-testid=progress-count]")).toHaveText("1 из 20");
});

test("preloads greeting avatars before opening a greeting", async ({ page }) => {
  await mockParticipantSession(page);
  let avatarRequests = 0;
  await page.route("**/avatars/*.png", async route => {
    avatarRequests += 1;
    await route.fulfill({
      status: 200,
      contentType: "image/png",
      headers: { "cache-control": "public, max-age=31536000, immutable" },
      body: Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADUlEQVR4nGP4z8AAAAMBAQDJ/pLvAAAAAElFTkSuQmCC", "base64")
    });
  });
  await page.route("**/api/greetings", route =>
    route.fulfill({
      status: 200,
      contentType: "application/json",
      body: JSON.stringify(presentationResponse([
        { ornament_number: 2, display_name: "Борис", surname: "Петров", first_name: "Борис", avatar_url: "/avatars/0123456789abcdef0123456789abcdef.png", message: "Счастья!" }
      ]))
    })
  );

  await page.goto("/#invite=valid-invite-token");
  await page.getByTestId("activate-invitation").click();
  await expect(page.locator("[data-testid=scene]")).toBeVisible();
  await expect.poll(() => avatarRequests).toBe(1);

  await page.locator("[data-testid=ornament-2]").click();
  const dialog = page.getByRole("dialog", { name: "С теплом, Борис" });
  const avatar = dialog.locator("[data-testid=participant-avatar]");
  await expect(avatar).toBeVisible();
  await expect.poll(() => avatar.evaluate(image => image.complete && image.naturalWidth > 0)).toBe(true);
});

test("greeting viewer navigates in deterministic ornament order and exposes dialog semantics", async ({ page }) => {
  await mockParticipantSession(page);
  await page.route("**/api/greetings", route =>
    route.fulfill({
      status: 200,
      contentType: "application/json",
      body: JSON.stringify(presentationResponse([
        { ornament_number: 2, display_name: "Борис", message: "Пусть сбудутся мечты!" },
        { ornament_number: 1, display_name: "Анна", message: "Счастья и здоровья!" }
      ]))
    })
  );

  await page.goto("/#invite=valid-invite-token");
  await page.getByTestId("activate-invitation").click();
  await expect(page.locator("[data-testid=scene]")).toBeVisible();
  await page.locator("[data-testid=ornament-1]").click();

  const dialog = page.getByRole("dialog", { name: "Анна" });
  await expect(dialog).toBeVisible();
  await page.screenshot({ path: test.info().outputPath("greeting-dialog.png"), fullPage: true });
  const close = dialog.getByRole("button", { name: "Закрыть поздравление" });
  const returnButton = dialog.getByRole("button", { name: "Вернуться к ёлке" });
  await expect.poll(() => dialog.evaluate(element => element.contains(document.activeElement))).toBe(true);
  await close.focus();
  await page.keyboard.press("Shift+Tab");
  await expect(returnButton).toBeFocused();
  await page.keyboard.press("Tab");
  await expect(close).toBeFocused();
  await expect(dialog.getByText("Поздравление 1 из 2")).toBeVisible();
  await expect(dialog.getByText("Счастья и здоровья!")).toBeVisible();

  await dialog.getByRole("button", { name: "Следующее поздравление" }).click();
  await expect(page.getByRole("dialog", { name: "Борис" })).toBeVisible();
  await expect(page.getByText("Поздравление 2 из 2")).toBeVisible();
  await expect(page.getByRole("dialog", { name: "Борис" }).getByText("Пусть сбудутся мечты!")).toBeVisible();

  await page.getByRole("dialog").getByRole("button", { name: "Предыдущее поздравление" }).click();
  await expect(page.getByRole("dialog", { name: "Анна" })).toBeVisible();
  await expect(page.locator("#greeting-dialog")).toHaveJSProperty("open", true);
  await expect.poll(() => page.locator("#greeting-dialog").evaluate(element =>
    element === document.activeElement || element.contains(document.activeElement)
  )).toBe(true);

  await expect(page.locator("#greeting-dialog")).toHaveAttribute("open", "");
  await expect(page.locator("#greeting-dialog")).toHaveJSProperty("open", true);
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await expect(page.locator("[data-testid=ornament-1]")).toBeFocused();
});

test("campaign summary drives the accessible progress indicator", async ({ page }) => {
  await mockParticipantSession(page);
  await page.route("**/api/campaign", route =>
    route.fulfill({
      status: 200,
      contentType: "application/json",
      body: JSON.stringify({ phase: "presentation", participant_count: 4, submitted_count: 2 })
    })
  );

  await page.goto("/#invite=valid-invite-token");
  await page.getByTestId("activate-invitation").click();
  const progress = page.getByRole("progressbar", { name: "Опубликованные поздравления" });
  await expect(progress).toHaveAttribute("aria-valuemin", "0");
  await expect(progress).toHaveAttribute("aria-valuemax", "4");
  await expect(progress).toHaveAttribute("aria-valuenow", "2");
  await expect(page.locator("[data-testid=progress-count]")).toHaveText("2 из 4");

});

test("presentation keeps its ornament cursor and live progress after an SSE insertion", async ({ page }) => {
  await mockParticipantSession(page);
  let publishUpdate = false;
  let greetingReads = 0;
  let eventConnections = 0;

  await page.route("**/api/greetings", route => {
    if (route.request().method() !== "GET") return route.continue();
    greetingReads += 1;
    const greetings = publishUpdate
      ? [
          { ornament_number: 1, display_name: "Вера", message: "Добра!" },
          { ornament_number: 2, display_name: "Анна", message: "Счастья!" },
          { ornament_number: 4, display_name: "Борис", message: "Пусть сбудутся мечты!" },
          { ornament_number: 6, display_name: "Галина", message: "Радости!" }
        ]
      : [
          { ornament_number: 2, display_name: "Анна", message: "Счастья!" },
          { ornament_number: 4, display_name: "Борис", message: "Пусть сбудутся мечты!" }
        ];
    return route.fulfill({
      status: 200,
      contentType: "application/json",
      headers: { "cache-control": "no-store" },
      body: JSON.stringify(presentationResponse(greetings))
    });
  });
  await page.route("**/api/activity", route => {
    const items = publishUpdate
      ? [
          { ornament_number: 1, display_name: "Вера", surname: "Вера", first_name: "Вера" },
          { ornament_number: 2, display_name: "Анна", surname: "Анна", first_name: "Анна" },
          { ornament_number: 4, display_name: "Борис", surname: "Петров", first_name: "Борис" },
          { ornament_number: 6, display_name: "Галина", surname: "Галина", first_name: "Галина" }
        ]
      : [
          { ornament_number: 2, display_name: "Анна", surname: "Иванова", first_name: "Анна" },
          { ornament_number: 4, display_name: "Борис", surname: "Петров", first_name: "Борис" }
        ];
    return route.fulfill({
      status: 200,
      contentType: "application/json",
      body: JSON.stringify(activityResponse(items, items.length))
    });
  });
  await page.route("**/api/events", route => {
    eventConnections += 1;
    return route.fulfill({
      status: 200,
      contentType: "text/event-stream",
      headers: { "cache-control": "no-cache" },
      body: "retry: 250\n\n"
    });
  });
  await page.route("**/api/leaderboard", route =>
    route.fulfill({ status: 200, contentType: "application/json", body: "[]" })
  );

  await page.goto("/#invite=valid-invite-token");
  await page.getByTestId("activate-invitation").click();
  await expect(page.locator("[data-testid=scene]")).toBeVisible();
  await page.getByRole("button", { name: "Начать презентацию" }).click();

  let dialog = page.getByRole("dialog", { name: "Анна" });
  await expect(dialog.getByText("Поздравление 1 из 2")).toBeVisible();
  await dialog.locator("[data-testid=presentation-navigation]")
    .getByRole("button", { name: "Следующее поздравление" }).click();
  dialog = page.getByRole("dialog", { name: "Борис" });
  await expect(dialog.getByText("Поздравление 2 из 2")).toBeVisible();

  // Pause while the SSE reconnects so the assertion is independent of slide timing.
  await dialog.locator("[data-testid=presentation-pause]").click();
  const previousConnections = eventConnections;
  publishUpdate = true;
  await expect.poll(() => eventConnections).toBeGreaterThan(previousConnections);
  await expect(dialog.getByText("Поздравление 3 из 4")).toBeVisible();
  await expect(dialog.locator("h2")).toHaveText("Борис");
  await expect(page.locator("[data-testid^=ornament-][data-presenting=true]"))
    .toHaveAttribute("aria-label", "Шар номер 4 с опубликованным поздравлением");
  expect(greetingReads).toBeGreaterThanOrEqual(2);
  await page.locator("[data-testid=presentation-exit]").click();
});

test("presentation pause freezes progress and resume continues the remaining interval", async ({ page }) => {
  // Simulate a delayed autoplay rejection after the user has already resumed.
  await page.addInitScript(() => {
    let playCalls = 0;
    HTMLMediaElement.prototype.play = function () {
      playCalls += 1;
      if (playCalls === 1) {
        return new Promise((_, reject) => {
          window.setTimeout(
            () => reject(new DOMException("Autoplay blocked", "NotAllowedError")),
            2500
          );
        });
      }
      return Promise.resolve();
    };
  });
  await mockParticipantSession(page);
  await page.route("**/api/greetings", route =>
    route.fulfill({
      status: 200,
      contentType: "application/json",
      body: JSON.stringify(presentationResponse([
        { ornament_number: 1, display_name: "Анна", message: "Счастья!" },
        { ornament_number: 2, display_name: "Борис", message: "Радости!" }
      ]))
    })
  );
  await page.route("**/api/leaderboard", route =>
    route.fulfill({ status: 200, contentType: "application/json", body: "[]" })
  );

  await page.goto("/#invite=valid-invite-token");
  await page.getByTestId("activate-invitation").click();
  await page.getByRole("button", { name: "Начать презентацию" }).click();
  let dialog = page.getByRole("dialog", { name: "Анна" });
  const fill = dialog.locator("[data-testid=presentation-progress-fill]").first();
  await page.waitForTimeout(700);
  await dialog.locator("[data-testid=presentation-pause]").click();
  await expect(fill).toHaveCSS("animation-play-state", "paused");
  // Let the browser finish the frame in which the paused state was applied.
  await page.evaluate(() =>
    new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)))
  );
  const pausedTime = await fill.evaluate(element =>
    element.getAnimations()[0]?.currentTime ?? 0
  );
  await page.waitForTimeout(700);
  const stillPausedTime = await fill.evaluate(element =>
    element.getAnimations()[0]?.currentTime ?? 0
  );
  expect(stillPausedTime).toBeCloseTo(pausedTime, 0);

  await dialog.locator("[data-testid=presentation-pause]").click();
  await expect(fill).toHaveCSS("animation-play-state", "running");
  await expect.poll(async () => fill.evaluate(element =>
    element.getAnimations()[0]?.currentTime ?? 0
  )).toBeGreaterThan(pausedTime);

  await expect(page.getByRole("dialog", { name: "Борис" })).toBeVisible({ timeout: 5000 });
  dialog = page.getByRole("dialog", { name: "Борис" });
  await expect(dialog.getByText("Поздравление 2 из 2")).toBeVisible();
  await page.locator("[data-testid=presentation-exit]").click();
});

test("presentation mode navigates greetings and supports audio controls and silent fallback", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await mockParticipantSession(page);
  await page.route("**/api/greetings", route =>
    route.fulfill({
      status: 200,
      contentType: "application/json",
      body: JSON.stringify(presentationResponse([
        { ornament_number: 2, display_name: "Борис", message: "Пусть сбудутся мечты!" },
        { ornament_number: 1, display_name: "Анна", message: "Счастья и здоровья!" }
      ]))
    })
  );
  await page.route("**/api/activity", route => route.fulfill({
    status: 200,
    contentType: "application/json",
    body: JSON.stringify(activityResponse([
      { ornament_number: 2, display_name: "Борис", surname: "Петров", first_name: "Борис" },
      { ornament_number: 1, display_name: "Анна", surname: "Иванова", first_name: "Анна" }
    ], 2))
  }));
  await page.route("**/api/leaderboard", route => route.fulfill({
    status: 200,
    contentType: "application/json",
    body: JSON.stringify([
      { display_name: "Иванова Анна", avatar_url: null, like_count: 2 },
      { display_name: "Петров Борис", avatar_url: null, like_count: 1 }
    ])
  }));
  await page.route("https://upload.wikimedia.org/**", route => route.abort());

  await page.goto("/#invite=valid-invite-token");
  await page.getByTestId("activate-invitation").click();
  await expect(page.locator("[data-testid=scene]")).toBeVisible();
  await page.getByRole("button", { name: "Начать презентацию" }).click();

  let dialog = page.getByRole("dialog", { name: "Анна" });
  await expect(dialog).toBeVisible();
  await expect(dialog.getByText("Поздравление 1 из 2")).toBeVisible();
  await page.screenshot({ path: test.info().outputPath("presentation-desktop.png"), fullPage: true });

  // Navigation and audio controls live in the floating dock inside the presentation dialog.
  await expect(dialog.locator("[data-testid=presentation-navigation] button")).toHaveCount(3);
  await expect(dialog.locator("[data-testid=presentation-audio-controls] button")).toHaveCount(2);
  await expect(dialog.getByRole("slider", { name: "Громкость музыки" })).toBeVisible();
  await expect(
    dialog.getByRole("button", {
      name: /Включить музыку и продолжить презентацию|Поставить музыку и презентацию на паузу/
    })
  ).toBeVisible();
  await expect(dialog.getByRole("button", { name: "Пауза или продолжение музыки" })).toHaveCount(0);
  const volume = dialog.getByRole("slider", { name: "Громкость музыки" });
  const initialVolume = Number(await volume.inputValue());
  await volume.focus();
  await page.keyboard.press("ArrowLeft");
  await expect.poll(async () => Number(await volume.inputValue())).toBeLessThan(initialVolume);
  await expect(dialog.getByText("Поздравление 1 из 2")).toBeVisible();

  const pauseButton = dialog.locator("[data-testid=presentation-pause]");
  await pauseButton.click();
  await expect(dialog.locator("[data-testid=presentation-progress-fill]").first()).toHaveCSS("animation-play-state", "paused");
  await pauseButton.click();
  await expect(dialog.locator("[data-testid=presentation-progress-fill]").first()).toHaveCSS("animation-play-state", "running");

  // Space must activate the focused button exactly once, not also trigger the global shortcut.
  await pauseButton.focus();
  await page.keyboard.press("Space");
  await expect(pauseButton).toHaveAttribute("aria-pressed", "true");
  await page.keyboard.press("Space");
  await expect(pauseButton).toHaveAttribute("aria-pressed", "false");
  await dialog.locator("[data-testid=presentation-navigation]").getByRole("button", { name: "Следующее поздравление" }).click();
  dialog = page.getByRole("dialog", { name: "Борис" });
  await expect(dialog).toBeVisible();
  await expect(dialog.getByText("Поздравление 2 из 2")).toBeVisible();
  await expect(page.locator("[data-testid^=ornament-][data-presenting=true]")).toHaveAttribute("aria-label", "Шар номер 2 с опубликованным поздравлением");
  // Voting is closed in presentation: results remain visible, but voting controls do not.
  await expect(dialog.locator("[data-testid=presentation-like]")).toHaveCount(0);

  // The last forward action must lead to a distinct finale, not a blank/overflow state.
  await dialog.locator("[data-testid=presentation-navigation]").getByRole("button", { name: "Следующее поздравление" }).click();
  const finale = page.locator("[data-testid=presentation-finale]");
  await expect(finale).toBeVisible();
  await expect(finale.locator("h2")).toHaveText("С Новым годом!");
  await expect(finale.getByText("Все 2 поздравлений просмотрены")).toBeVisible();
  await expect(finale.locator("[data-testid=presentation-leaderboard-likes]")).toHaveCount(2);
  await expect(finale.locator("[data-testid=presentation-leaderboard-likes]").first()).toContainText("♥");

  // Replay starts from the first greeting and restores its ornament highlight.
  // Footer controls are siblings of the finale content inside the presentation card.
  await page.getByRole("button", { name: "Повторить" }).click();
  await expect(page.locator("[data-testid=presentation-finale]")).toHaveCount(0);
  dialog = page.getByRole("dialog", { name: "Анна" });
  await expect(dialog).toBeVisible();
  await expect(dialog.getByText("Поздравление 1 из 2")).toBeVisible();
  await expect(page.locator("[data-testid^=ornament-][data-presenting=true]")).toHaveAttribute("aria-label", "Ваш шар номер 1");

  await page.getByRole("button", { name: "Включить или выключить звук" }).click();
  await page.getByRole("slider", { name: "Громкость музыки" }).fill("0.4");
  await page.locator("[data-testid=presentation-exit]").click();
  await expect(page.locator("[data-testid=presentation-overlay]")).toHaveCount(0);
  await expect(page.locator("[data-testid=scene]")).toBeVisible();
});

test("presentation phase shows results without exposing voting controls", async ({ page }) => {
  await mockParticipantSession(page);
  await page.route("**/api/greetings", route =>
    route.fulfill({
      status: 200,
      contentType: "application/json",
      body: JSON.stringify(presentationResponse([
        { ornament_number: 1, display_name: "Анна", message: "Счастья и здоровья!", like_count: 3 },
        { ornament_number: 2, display_name: "Борис", message: "Пусть сбудутся мечты!", like_count: 1 }
      ]))
    })
  );

  await page.goto("/#invite=valid-invite-token");
  await page.getByTestId("activate-invitation").click();
  await expect(page.locator("[data-testid=presentation-panel]")).toBeVisible();
  await expect(page.getByTestId("activity-feed")).toHaveCount(0);
  await expect(page.getByLabel("Поздравления команды")).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Презентация" })).toHaveCount(0);
  await page.getByRole("button", { name: "Начать презентацию" }).click();
  const dialog = page.getByRole("dialog", { name: "Анна" });
  await expect(dialog).toBeVisible();
  await expect(dialog.getByText("Поздравление 1 из 2")).toBeVisible();
  await expect(dialog.locator("[data-testid=presentation-like]")).toHaveCount(0);
  await dialog.locator("[data-testid=presentation-navigation]")
    .getByRole("button", { name: "Следующее поздравление" }).click();
  const nextDialog = page.getByRole("dialog", { name: "Борис" });
  await expect(nextDialog).toBeVisible();
  await expect(nextDialog.locator("[data-testid=presentation-like]")).toHaveCount(0);
  await page.locator("[data-testid=presentation-exit]").click();
});

test("presentation mode handles an empty campaign without starting audio", async ({ page }) => {
  await mockParticipantSession(page);
  await page.goto("/#invite=valid-invite-token");
  await page.getByTestId("activate-invitation").click();
  await expect(page.locator("[data-testid=scene]")).toBeVisible();
  await page.getByRole("button", { name: "Начать презентацию" }).click();

  const dialog = page.getByRole("dialog", { name: "Ёлка ждёт добрых слов" });
  await expect(dialog).toBeVisible();
  await expect(dialog.getByText("Пока пусто")).toBeVisible();
  await page.locator("[data-testid=presentation-exit]").click();
  await expect(page.locator("[data-testid=presentation-overlay]")).toHaveCount(0);
});

test("admin campaign size controls enforce the supported participant-count bounds", async ({ page }) => {
  await page.route("**/api/me", route =>
    route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify(admin) })
  );
  await page.route("**/api/campaign", route =>
    route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify({ phase: "presentation", participant_count: 0, submitted_count: 0 }) })
  );
  await page.route("**/api/greetings", route =>
    route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify(presentationResponse([])) })
  );
  await page.route("**/api/events", route =>
    route.fulfill({ status: 200, contentType: "text/event-stream", body: ": connected\n\n" })
  );
  await page.route("**/api/admin/participants", route =>
    route.fulfill({ status: 200, contentType: "application/json", body: "[]" })
  );
  let creationRequests = 0;
  await page.route("**/api/admin/campaigns", route => {
    if (route.request().method() === "POST") {
      creationRequests += 1;
      return route.fulfill({ status: 400, contentType: "application/json", body: JSON.stringify({ message: "unexpected creation request" }) });
    }
    return route.fulfill({ status: 200, contentType: "application/json", body: "[]" });
  });

  await page.goto("/#/admin");
  await page.getByRole("button", { name: "+ Новая кампания" }).click();
  await page.getByRole("textbox", { name: "Название кампании" }).fill("Кампания на границе");

  const decrease = page.getByRole("button", { name: "Уменьшить количество участников" });
  const increase = page.getByRole("button", { name: "Увеличить количество участников" });
  for (let i = 0; i < 19; i += 1) await decrease.click();
  await expect(decrease).toBeDisabled();
  await expect(page.locator("output[aria-live=polite]")).toHaveText("1");
  for (let i = 0; i < 34; i += 1) await increase.click();
  await expect(increase).toBeDisabled();
  await expect(page.locator("output[aria-live=polite]")).toHaveText("35");
  expect(creationRequests).toBe(0);
});

test("admin can create and delete a named campaign with exact-name confirmation", async ({ page }) => {
  let campaigns = [{
    id: "legacy-default", phase: "writing", name: "Существующая кампания", created_at: 1,
    participant_count: 0, submitted_count: 0
  }];
  let deleteRequest = null;

  await page.route("**/api/me", route =>
    route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify(admin) })
  );
  await page.route("**/api/campaign", route =>
    route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify({ phase: "presentation", participant_count: 0, submitted_count: 0 }) })
  );
  await page.route("**/api/greetings", route =>
    route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify(presentationResponse([])) })
  );
  await page.route("**/api/admin/participants", route =>
    route.fulfill({ status: 200, contentType: "application/json", body: "[]" })
  );
  await page.route("**/api/events", route =>
    route.fulfill({ status: 200, contentType: "text/event-stream", body: ": connected\n\n" })
  );
  await page.route("**/api/admin/campaigns", async route => {
    const request = route.request();
    if (request.method() === "GET") {
      return route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify(campaigns) });
    }
    if (request.method() === "POST") {
      expect(request.headers()["x-csrf-token"]).toBe("csrf-admin");
      expect(request.postDataJSON()).toEqual({ name: "Зимний вечер", participant_count: 2 });
      const created = {
        id: "new-campaign", phase: "writing", name: "Зимний вечер", created_at: 2,
        participant_count: 2, submitted_count: 0
      };
      campaigns = [...campaigns, created];
      return route.fulfill({
        status: 201,
        contentType: "application/json",
        body: JSON.stringify({
          campaign: created,
          invitations: [
            { ornament_number: 1, token: "winter-one" },
            { ornament_number: 2, token: "winter-two" }
          ]
        })
      });
    }
    return route.continue();
  });
  await page.route("**/api/admin/campaigns/new-campaign/participants", route =>
    route.fulfill({ status: 200, contentType: "application/json", body: "[]" })
  );
  await page.route("**/api/admin/campaigns/new-campaign", async route => {
    const request = route.request();
    expect(request.method()).toBe("DELETE");
    expect(request.headers()["x-csrf-token"]).toBe("csrf-admin");
    expect(request.postDataJSON()).toEqual({ confirm_name: "Зимний вечер" });
    deleteRequest = request;
    campaigns = campaigns.filter(item => item.id !== "new-campaign");
    return route.fulfill({ status: 204 });
  });

  await page.goto("/#/admin");
  await expect(page.getByRole("heading", { name: "Кампании" })).toBeVisible();
  await page.getByRole("button", { name: "+ Новая кампания" }).click();
  await page.getByRole("textbox", { name: "Название кампании" }).fill("Зимний вечер");
  const decrease = page.getByRole("button", { name: "Уменьшить количество участников" });
  for (let i = 0; i < 18; i += 1) await decrease.click();
  await expect(page.locator("output[aria-live=polite]")).toHaveText("2");
  await page.getByRole("button", { name: "Создать и получить ссылки" }).click();

  await expect(page.getByText("Зимний вечер", { exact: true })).toBeVisible();
  await expect(page.getByLabel("Ссылка для шара №1")).toHaveValue(/#invite=winter-one$/);
  await page.screenshot({ path: test.info().outputPath("admin-links-dialog.png"), fullPage: true });
  const createdLinksDialog = page.getByRole("dialog", { name: "Ссылки готовы" });
  await createdLinksDialog.getByRole("checkbox", { name: "Я сохранил все ссылки приглашения" }).check();
  await createdLinksDialog.getByRole("button", { name: "Готово" }).click();
  const legacyCard = page.locator("[data-testid=admin-item]").filter({ hasText: "Системная кампания — удаление запрещено" });
  await expect(legacyCard.getByRole("button", { name: "Удалить кампанию" })).toHaveCount(0);

  const campaignCard = page.locator("[data-testid=admin-item]").filter({ hasText: "Зимний вечер" });
  await campaignCard.getByRole("button", { name: "Участники и приглашения" }).click();
  await expect(page.getByRole("heading", { name: "Зимний вечер" })).toBeVisible();
  await page.getByRole("tab", { name: "Настройки" }).click();
  await page.getByRole("button", { name: "Удалить кампанию…" }).click();
  const deleteDialog = page.getByRole("dialog", { name: "Удалить кампанию?" });
  await expect(deleteDialog).toBeVisible();
  await deleteDialog.getByRole("textbox", { name: "Введите название кампании для подтверждения" }).fill("Зимний вечер");
  await deleteDialog.getByRole("button", { name: "Удалить навсегда" }).click();
  await expect.poll(() => deleteRequest !== null).toBe(true);
  await expect(campaignCard).toHaveCount(0);
  await expect(page.getByText("Кампания «Зимний вечер» удалена.")).toBeVisible();
});


test("admin manages invitations within the selected campaign scope", async ({ page }) => {
  const campaign = {
    id: "winter-2026", phase: "writing", name: "Зимняя кампания", created_at: 1,
    participant_count: 2, submitted_count: 0
  };
  const participants = [
    { ornament_number: 1, activated: false, submitted: false, revoked: false, display_name: null, created_at: 1, used_at: null },
    { ornament_number: 2, activated: false, submitted: false, revoked: false, display_name: null, created_at: 1, used_at: null }
  ];
  const calls = { list: 0, links: 0, add: 0, reissue: 0, revoke: 0 };

  await page.route("**/api/me", route =>
    route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify(admin) })
  );
  await page.route("**/api/campaign", route =>
    route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify({ phase: "presentation", participant_count: 0, submitted_count: 0 }) })
  );
  await page.route("**/api/greetings", route =>
    route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify(presentationResponse([])) })
  );
  await page.route("**/api/admin/participants", route =>
    route.fulfill({ status: 200, contentType: "application/json", body: "[]" })
  );
  await page.route("**/api/events", route =>
    route.fulfill({ status: 200, contentType: "text/event-stream", body: ": connected\n\n" })
  );
  await page.route("**/api/admin/campaigns", route =>
    route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify([campaign]) })
  );
  await page.route("**/api/admin/campaigns/winter-2026/participants", route => {
    calls.list += 1;
    return route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify(participants) });
  });
  await page.route("**/api/admin/campaigns/winter-2026/links", route => {
    calls.links += 1;
    return route.fulfill({
      status: 200,
      contentType: "application/json",
      body: JSON.stringify({
        phase: "writing",
        likes_limit: 5,
        items: [1, 2].map(ornament_number => ({
          ornament_number, activated: false, submitted: false, revoked: false,
          surname: null, first_name: null, avatar_filename: null,
          created_at: 1, activated_at: null, entry_count: 0, last_entry_at: null,
          likes_given: 0, token: null
        }))
      })
    });
  });
  await page.route("**/api/admin/campaigns/winter-2026/invitations", async route => {
    expect(route.request().method()).toBe("POST");
    expect(route.request().headers()["x-csrf-token"]).toBe("csrf-admin");
    expect(route.request().postDataJSON()).toEqual({ count: 2 });
    calls.add += 1;
    return route.fulfill({
      status: 201,
      contentType: "application/json",
      body: JSON.stringify([
        { ornament_number: 3, token: "winter-three" },
        { ornament_number: 4, token: "winter-four" }
      ])
    });
  });
  await page.route("**/api/admin/campaigns/winter-2026/invitations/1/reissue", async route => {
    expect(route.request().method()).toBe("POST");
    expect(route.request().headers()["x-csrf-token"]).toBe("csrf-admin");
    calls.reissue += 1;
    return route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify({ token: "winter-one-reissued" }) });
  });
  await page.route("**/api/admin/campaigns/winter-2026/invitations/2/revoke", async route => {
    expect(route.request().method()).toBe("POST");
    expect(route.request().headers()["x-csrf-token"]).toBe("csrf-admin");
    calls.revoke += 1;
    return route.fulfill({ status: 204 });
  });

  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto("/#/admin");
  const campaignCard = page.locator("[data-testid=admin-item]").filter({ hasText: "Зимняя кампания" });
  await campaignCard.getByRole("button", { name: "Участники и приглашения" }).click();
  await expect(page.getByRole("heading", { name: "Зимняя кампания" })).toBeVisible();
  await expect(page.getByText("Шар №1")).toBeVisible();
  await page.getByRole("tab", { name: "Ссылки" }).click();
  await page.screenshot({ path: test.info().outputPath("admin-campaign-desktop.png"), fullPage: true });

  await page.getByRole("spinbutton", { name: "Количество новых приглашений" }).fill("2");
  await page.getByRole("button", { name: "Добавить приглашения" }).click();
  await expect.poll(() => calls.add).toBe(1);
  await expect(page.getByLabel("Ссылка для шара №3")).toHaveValue(/#invite=winter-three$/);
  const linksDialog = page.getByRole("dialog", { name: "Ссылки готовы" });
  await linksDialog.getByRole("checkbox", { name: "Я сохранил все ссылки приглашения" }).check();
  await linksDialog.getByRole("button", { name: "Готово" }).click();

  const participantOneCard = page.locator('[data-testid="admin-link-row"][data-slot="1"]');
  await participantOneCard.getByRole("button", { name: "Меню ссылки: слот 1" }).click();
  page.once("dialog", dialog => dialog.accept());
  await page.getByRole("menuitem", { name: "Перевыпустить ссылку" }).click();
  await expect.poll(() => calls.reissue).toBe(1);
  await expect(page.getByLabel("Ссылка для шара №1")).toHaveValue(/#invite=winter-one-reissued$/);
  const reissuedDialog = page.getByRole("dialog", { name: "Ссылки готовы" });
  await reissuedDialog.getByRole("checkbox", { name: "Я сохранил все ссылки приглашения" }).check();
  await reissuedDialog.getByRole("button", { name: "Готово" }).click();

  await page.getByRole("tab", { name: "Участники" }).click();
  page.once("dialog", dialog => dialog.accept());
  const participantTwoCard = page.locator('[data-testid="admin-item"]').filter({ hasText: "Шар №2" });
  await participantTwoCard.getByRole("button", { name: "Ещё" }).click();
  await participantTwoCard.getByRole("button", { name: "Отозвать" }).click();
  await expect.poll(() => calls.revoke).toBe(1);
  await expect.poll(() => calls.list).toBeGreaterThan(1);
  await expect.poll(() => calls.links).toBeGreaterThan(1);
});

test("admin keeps the selected tab mounted across greeting_submitted reconciliation", async ({ page }) => {
  await page.addInitScript(() => {
    class MockEventSource {
      static instances = [];
      listeners = new Map();
      constructor(url) {
        this.url = url;
        MockEventSource.instances.push(this);
      }
      addEventListener(name, callback) {
        const listeners = this.listeners.get(name) || [];
        listeners.push(callback);
        this.listeners.set(name, listeners);
      }
      removeEventListener(name, callback) {
        this.listeners.set(name, (this.listeners.get(name) || []).filter(item => item !== callback));
      }
      close() {}
    }
    window.EventSource = MockEventSource;
    window.__emitCongratisEvent = name => {
      for (const source of MockEventSource.instances) {
        for (const callback of source.listeners.get(name) || []) callback(new Event(name));
      }
    };
  });

  const campaign = {
    id: "sse-tab-campaign",
    phase: "writing",
    name: "Кампания SSE",
    created_at: 1,
    participant_count: 8,
    submitted_count: 1,
    online_count: 0
  };
  let campaignListRequests = 0;
  await page.route("**/api/me", route =>
    route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify(admin) })
  );
  await page.route("**/api/admin/participants", route =>
    route.fulfill({ status: 200, contentType: "application/json", body: "[]" })
  );
  await page.route("**/api/campaign", route =>
    route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify({ phase: "presentation", participant_count: 0, submitted_count: 0 }) })
  );
  await page.route("**/api/greetings", route =>
    route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify(presentationResponse([])) })
  );
  await page.route("**/api/admin/campaigns", route => {
    campaignListRequests += 1;
    return route.fulfill({
      status: 200,
      contentType: "application/json",
      body: JSON.stringify([campaign])
    });
  });
  await page.route("**/api/admin/campaigns/sse-tab-campaign/participants", route =>
    route.fulfill({ status: 200, contentType: "application/json", body: "[]" })
  );
  await page.route("**/api/admin/campaigns/sse-tab-campaign/links", route =>
    route.fulfill({
      status: 200,
      contentType: "application/json",
      body: JSON.stringify({ phase: "writing", likes_limit: 5, items: [] })
    })
  );

  await page.goto("/#/admin");
  const card = page.locator("[data-testid=admin-item]").filter({ hasText: "Кампания SSE" });
  await card.getByRole("button", { name: "Участники и приглашения" }).click();
  await page.getByRole("tab", { name: "Ссылки" }).click();
  await expect(page.getByTestId("admin-links-page")).toBeVisible();
  await expect(page.getByRole("tab", { name: "Ссылки" })).toHaveAttribute("aria-selected", "true");

  campaign.submitted_count = 2;
  await page.evaluate(() => window.__emitCongratisEvent("greeting_submitted"));
  await expect.poll(() => campaignListRequests).toBeGreaterThan(1);
  await expect(page.getByText("2 / 8")).toBeVisible();
  await expect(page.getByRole("tab", { name: "Ссылки" })).toHaveAttribute("aria-selected", "true");
  await expect(page.getByTestId("admin-links-page")).toBeVisible();
});


test("admin discards stale participant responses across an A to B to A campaign switch", async ({ page }) => {
  await page.addInitScript(() => {
    class MockEventSource {
      addEventListener() {}
      removeEventListener() {}
      close() {}
    }
    window.EventSource = MockEventSource;
  });

  const campaignA = {
    id: "campaign-a", phase: "writing", name: "Кампания A", created_at: 1,
    participant_count: 1, submitted_count: 0, online_count: 0
  };
  const campaignB = {
    id: "campaign-b", phase: "writing", name: "Кампания B", created_at: 2,
    participant_count: 1, submitted_count: 0, online_count: 0
  };
  const participant = ornament_number => ({
    ornament_number, activated: false, submitted: false, revoked: false,
    display_name: null, surname: null, first_name: null, avatar_filename: null,
    created_at: 1, used_at: null
  });
  let aRequests = 0;

  await page.route("**/api/me", route =>
    route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify(admin) })
  );
  await page.route("**/api/admin/participants", route =>
    route.fulfill({ status: 200, contentType: "application/json", body: "[]" })
  );
  await page.route("**/api/admin/campaigns", route =>
    route.fulfill({
      status: 200,
      contentType: "application/json",
      body: JSON.stringify([campaignA, campaignB])
    })
  );
  await page.route("**/api/admin/campaigns/campaign-a/participants", async route => {
    aRequests += 1;
    if (aRequests === 1) {
      await new Promise(resolve => setTimeout(resolve, 500));
      try {
        await route.fulfill({
          status: 200,
          contentType: "application/json",
          body: JSON.stringify([participant(1)])
        });
      } catch {
        // The selected-ID signal may have cancelled this obsolete fetch.
      }
      return;
    }
    return route.fulfill({
      status: 200,
      contentType: "application/json",
      body: JSON.stringify([participant(3)])
    });
  });
  await page.route("**/api/admin/campaigns/campaign-b/participants", route =>
    route.fulfill({
      status: 200,
      contentType: "application/json",
      body: JSON.stringify([participant(2)])
    })
  );

  await page.goto("/#/admin");
  await expect.poll(() => aRequests).toBeGreaterThan(0);
  const initialARequests = aRequests;
  const cardB = page.locator("[data-testid=admin-item]").filter({ hasText: "Кампания B" });
  await cardB.getByRole("button", { name: "Участники и приглашения" }).click();
  await expect(page.getByRole("heading", { name: "Кампания B" })).toBeVisible();
  await expect(page.getByText("Шар №2")).toBeVisible();

  const cardA = page.locator("[data-testid=admin-item]").filter({ hasText: "Кампания A" });
  await cardA.getByRole("button", { name: "Участники и приглашения" }).click();
  await expect(page.getByRole("heading", { name: "Кампания A" })).toBeVisible();
  await expect(page.getByText("Шар №3")).toBeVisible();
  await expect.poll(() => aRequests).toBeGreaterThan(initialARequests);

  await page.waitForTimeout(600);
  await expect(page.getByText("Шар №3")).toBeVisible();
  await expect(page.getByText("Шар №1")).toHaveCount(0);
});


test("admin Writing phase shows collection progress and hides the premature leaderboard", async ({ page }) => {
  const campaign = {
    id: "writing-campaign",
    phase: "writing",
    name: "Сбор поздравлений",
    created_at: 1,
    participant_count: 8,
    submitted_count: 2,
    online_count: 1
  };

  await page.route("**/api/me", route =>
    route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify(admin) })
  );
  await page.route("**/api/admin/participants", route =>
    route.fulfill({ status: 200, contentType: "application/json", body: "[]" })
  );
  await page.route("**/api/admin/campaigns", route =>
    route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify([campaign]) })
  );
  await page.route("**/api/admin/campaigns/writing-campaign/participants", route =>
    route.fulfill({ status: 200, contentType: "application/json", body: "[]" })
  );

  await page.goto("/#/admin");
  const campaignCard = page.locator("[data-testid=admin-item]").filter({ hasText: "Сбор поздравлений" });
  await expect(campaignCard.locator('[data-phase="writing"]')).toHaveText("Сбор");
  await campaignCard.getByRole("button", { name: "Участники и приглашения" }).click();

  const phasePanel = page.getByTestId("admin-writing-phase-panel");
  await expect(phasePanel).toBeVisible();
  await expect(phasePanel).toContainText("Отправлено поздравлений: 2 из 8");
  await expect(page.getByTestId("admin-writing-readiness"))
    .toContainText("Нужно ещё 1");
  await expect(page.getByRole("progressbar", { name: "Прогресс до голосования" }))
    .toHaveAttribute("aria-valuenow", "2");
  await expect(page.getByRole("tab", { name: "Участники" })).toBeVisible();
  await expect(page.getByRole("tab", { name: "Ссылки" })).toBeVisible();
  await expect(page.getByRole("tab", { name: "Настройки" })).toBeVisible();
  await expect(page.getByRole("tab", { name: "Лидерборд" })).toHaveCount(0);
});


test("admin Voting phase preserves participant anonymity while exposing moderator links", async ({ page }) => {
  const campaign = {
    id: "voting-campaign",
    phase: "voting",
    name: "Анонимное голосование",
    created_at: 1,
    participant_count: 8,
    submitted_count: 6,
    online_count: 2
  };

  await page.route("**/api/me", route =>
    route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify(admin) })
  );
  await page.route("**/api/admin/participants", route =>
    route.fulfill({ status: 200, contentType: "application/json", body: "[]" })
  );
  await page.route("**/api/admin/campaigns", route =>
    route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify([campaign]) })
  );
  await page.route("**/api/admin/campaigns/voting-campaign/participants", route =>
    route.fulfill({
      status: 409,
      contentType: "application/json",
      body: JSON.stringify({ message: "Список участников скрыт во время голосования" })
    })
  );
  await page.route("**/api/admin/campaigns/voting-campaign/links", route =>
    route.fulfill({
      status: 200,
      contentType: "application/json",
      body: JSON.stringify({
        phase: "voting",
        likes_limit: 5,
        items: [{
          ornament_number: 1, activated: true, submitted: true, revoked: false,
          surname: "Иванов", first_name: "Иван", avatar_filename: null,
          created_at: 1, activated_at: 2, entry_count: 3, last_entry_at: 3,
          likes_given: 2, token: "voting-participant-token"
        }]
      })
    })
  );
  let reissueCalls = 0;
  await page.route("**/api/admin/campaigns/voting-campaign/invitations/4/reissue", async route => {
    expect(route.request().method()).toBe("POST");
    expect(route.request().headers()["x-csrf-token"]).toBe("csrf-admin");
    reissueCalls += 1;
    return route.fulfill({
      status: 200,
      contentType: "application/json",
      body: JSON.stringify({ token: "voting-emergency-token" })
    });
  });

  await page.goto("/#/admin");
  const campaignCard = page.locator("[data-testid=admin-item]").filter({ hasText: campaign.name });
  await expect(campaignCard.locator('[data-phase="voting"]')).toHaveText("Голосование");
  await campaignCard.getByRole("button", { name: "Участники и приглашения" }).click();

  await expect(page.getByTestId("admin-voting-phase-summary")).toHaveCount(0);
  await expect(page.getByRole("tab", { name: "Голосование" })).toBeVisible();
  await expect(page.getByRole("tab", { name: "Настройки" })).toBeVisible();
  await expect(page.getByRole("tab", { name: "Участники" })).toHaveCount(0);
  await expect(page.getByRole("tab", { name: "Ссылки" })).toBeVisible();
  await expect(page.getByRole("tab", { name: "Результаты" })).toHaveCount(0);

  const votingPanel = page.getByTestId("admin-voting-phase-panel");
  await expect(votingPanel).toBeVisible();
  await expect(votingPanel).toContainText("Анонимное голосование");
  await expect(votingPanel).toContainText("6 из 8");
  await expect(votingPanel).toContainText("Анонимность голосования действует для участников.");
  await expect(votingPanel).toContainText("Личные ссылки, входы и активность участников доступны во вкладке «Ссылки».");
  await expect(page.getByText("Список участников скрыт во время голосования")).toHaveCount(0);
  await expect(page.getByText("Всего лайков")).toHaveCount(0);

  await page.getByRole("tab", { name: "Ссылки" }).click();
  const moderatorRow = page.getByTestId("admin-link-row").filter({ hasText: "Иванов Иван" });
  await expect(moderatorRow).toBeVisible();
  await expect(moderatorRow).toContainText("3");
  await expect(moderatorRow).toContainText("2 из 5");

  await page.getByRole("tab", { name: "Настройки" }).click();
  await expect(page.getByRole("heading", { name: "Аварийный сброс приглашения" })).toBeVisible();
  await page.getByRole("spinbutton", { name: "Номер шара для аварийного сброса" }).fill("4");
  page.once("dialog", dialog => dialog.accept());
  await page.getByRole("button", { name: "Перевыпустить ссылку и завершить сессии" }).click();
  await expect.poll(() => reissueCalls).toBe(1);
  await expect(page.getByLabel("Ссылка для шара №4")).toHaveValue(/#invite=voting-emergency-token$/);
});

test("admin Presentation phase shows results placeholder without inventing a leaderboard", async ({ page }) => {
  const campaign = {
    id: "presentation-campaign",
    phase: "presentation",
    name: "Итоги года",
    created_at: 1,
    participant_count: 8,
    submitted_count: 7,
    online_count: 1
  };
  const participantProjection = [{
    ornament_number: 1,
    activated: true,
    submitted: true,
    revoked: false,
    online: true,
    filling: false,
    display_name: "Участник",
    surname: "Иванов",
    first_name: "Иван",
    avatar_filename: null,
    created_at: 1,
    used_at: 2,
    like_count: 0
  }];

  await page.route("**/api/me", route =>
    route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify(admin) })
  );
  await page.route("**/api/admin/participants", route =>
    route.fulfill({ status: 200, contentType: "application/json", body: "[]" })
  );
  await page.route("**/api/admin/campaigns", route =>
    route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify([campaign]) })
  );
  await page.route("**/api/admin/campaigns/presentation-campaign/participants", route =>
    route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify(participantProjection) })
  );

  await page.goto("/#/admin");
  const campaignCard = page.locator("[data-testid=admin-item]").filter({ hasText: campaign.name });
  await expect(campaignCard.locator('[data-phase="presentation"]')).toHaveText("Презентация");
  await campaignCard.getByRole("button", { name: "Участники и приглашения" }).click();

  await expect(page.getByTestId("admin-presentation-phase-summary")).toHaveCount(0);
  await expect(page.getByRole("tab", { name: "Результаты" })).toBeVisible();
  await expect(page.getByRole("tab", { name: "Настройки" })).toBeVisible();
  await expect(page.getByRole("tab", { name: "Участники" })).toHaveCount(0);
  await expect(page.getByRole("tab", { name: "Ссылки" })).toBeVisible();

  const resultsPanel = page.getByTestId("admin-presentation-results-panel");
  await expect(resultsPanel).toBeVisible();
  await expect(resultsPanel).toContainText("Итоговый рейтинг появится здесь");
  await expect(resultsPanel).toContainText("7 из 8");
  await expect(resultsPanel).toContainText("не подменяются нулями");
  await expect(page.getByText("Участник", { exact: true })).toHaveCount(0);
  await expect(page.getByText("Всего лайков")).toHaveCount(0);
});

function phaseCampaign(overrides = {}) {
  return {
    id: "phase-campaign",
    phase: "writing",
    name: "Переходы фаз",
    created_at: 1,
    participant_count: 8,
    submitted_count: 2,
    online_count: 0,
    ...overrides
  };
}

async function openPhaseCampaign(page, state, advance) {
  await page.route("**/api/me", route =>
    route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify(admin) })
  );
  await page.route("**/api/admin/participants", route =>
    route.fulfill({ status: 200, contentType: "application/json", body: "[]" })
  );
  await page.route("**/api/admin/campaigns", route =>
    route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify([state.campaign]) })
  );
  await page.route("**/api/admin/campaigns/phase-campaign/participants", route =>
    route.fulfill({ status: 200, contentType: "application/json", body: "[]" })
  );
  await page.route("**/api/admin/campaigns/phase-campaign/links", route =>
    route.fulfill({
      status: 200,
      contentType: "application/json",
      body: JSON.stringify({ phase: state.campaign.phase, likes_limit: 5, items: [] })
    })
  );
  await page.route("**/api/admin/campaigns/phase-campaign/phase/advance", advance);
  await page.goto("/#/admin");
  const card = page.locator("[data-testid=admin-item]").filter({ hasText: state.campaign.name });
  await card.getByRole("button", { name: "Участники и приглашения" }).click();
}

test("admin Writing → Voting button is locked until three greetings are submitted", async ({ page }) => {
  const state = { campaign: phaseCampaign({ submitted_count: 2 }) };
  const requests = [];
  await openPhaseCampaign(page, state, async route => {
    requests.push(JSON.parse(route.request().postData() ?? "{}"));
    expect(route.request().headers()["x-csrf-token"]).toBe("csrf-admin");
    state.campaign = phaseCampaign({ phase: "voting", submitted_count: 3 });
    return route.fulfill({
      status: 200,
      contentType: "application/json",
      body: JSON.stringify({ campaign_id: "phase-campaign", previous_phase: "writing", phase: "voting" })
    });
  });

  const advance = page.getByTestId("admin-advance-to-voting");
  await expect(advance).toBeDisabled();
  await expect(page.getByTestId("admin-writing-readiness")).toContainText("Нужно ещё 1");

  // Третье поздравление приходит с очередным обновлением списка.
  state.campaign = phaseCampaign({ submitted_count: 3 });
  await page.getByRole("button", { name: "Обновить" }).click();
  await expect(advance).toBeEnabled();
  await expect(page.getByTestId("admin-writing-readiness")).toContainText("Можно переходить");

  await advance.click();
  await expect(page.getByTestId("admin-phase-voting-actions")).toBeVisible();
  await expect(page.getByTestId("admin-phase-notice")).toContainText("Голосование открыто");
  expect(requests).toEqual([{ expected_phase: "writing" }]);
});

test("admin Voting → Presentation asks for confirmation and sends one request", async ({ page }) => {
  const state = { campaign: phaseCampaign({ phase: "voting", submitted_count: 6 }) };
  let calls = 0;
  await openPhaseCampaign(page, state, async route => {
    calls += 1;
    await new Promise(resolve => setTimeout(resolve, 300));
    state.campaign = phaseCampaign({ phase: "presentation", submitted_count: 6 });
    return route.fulfill({
      status: 200,
      contentType: "application/json",
      body: JSON.stringify({ campaign_id: "phase-campaign", previous_phase: "voting", phase: "presentation" })
    });
  });

  await page.getByTestId("admin-advance-to-presentation").click();
  const dialog = page.getByRole("dialog", { name: "Перейти к презентации?" });
  await expect(dialog).toBeVisible();
  await dialog.getByRole("button", { name: "Отмена" }).click();
  await expect(dialog).toBeHidden();
  expect(calls).toBe(0);

  await page.getByTestId("admin-advance-to-presentation").click();
  const confirm = page.getByTestId("admin-confirm-presentation");
  await confirm.dblclick();
  await expect(page.getByTestId("admin-phase-presentation-done")).toBeVisible();
  await expect(page.getByTestId("admin-advance-to-presentation")).toHaveCount(0);
  expect(calls).toBe(1);
});

test("admin phase advance reports PHASE_MISMATCH, NOT_ENOUGH_GREETINGS and generic errors", async ({ page }) => {
  const state = { campaign: phaseCampaign({ submitted_count: 3 }) };
  const replies = [
    () => {
      state.campaign = phaseCampaign({ phase: "voting", submitted_count: 3 });
      return { status: 409, body: { code: "PHASE_MISMATCH", message: "Фаза кампании уже изменилась." } };
    },
    () => ({
      status: 409,
      body: { code: "NOT_ENOUGH_GREETINGS", message: "Мало", details: { required: 3, actual: 2 } }
    }),
    () => ({ status: 500, body: { message: "Не удалось изменить фазу кампании" } })
  ];
  await openPhaseCampaign(page, state, route => {
    const reply = replies.shift()();
    return route.fulfill({
      status: reply.status,
      contentType: "application/json",
      body: JSON.stringify(reply.body)
    });
  });

  // 1. Конкурентное изменение: данные обновляются, интерфейс уже на новой фазе.
  await page.getByTestId("admin-advance-to-voting").click();
  await expect(page.getByTestId("admin-phase-notice")).toContainText("Фаза уже изменена");
  await expect(page.getByTestId("admin-phase-voting-actions")).toBeVisible();

  // 2. Недостаточно поздравлений: показываем актуальное число и возвращаем кнопку в работу.
  state.campaign = phaseCampaign({ submitted_count: 3 });
  await page.getByRole("button", { name: "Обновить" }).click();
  await page.getByTestId("admin-advance-to-voting").click();
  await expect(page.getByTestId("admin-phase-notice")).toContainText("отправлено 2 из 3");

  // 3. Прочая ошибка: понятное сообщение, кнопка не зависает.
  state.campaign = phaseCampaign({ submitted_count: 3 });
  await page.getByRole("button", { name: "Обновить" }).click();
  await page.getByTestId("admin-advance-to-voting").click();
  await expect(page.getByTestId("admin-phase-notice")).toContainText("Не удалось изменить фазу кампании");
  await expect(page.getByTestId("admin-advance-to-voting")).toBeEnabled();
});


test("admin can see participant identities, entry counts and likes on the links page during voting", async ({ page }) => {
  const campaign = phaseCampaign({ phase: "voting", submitted_count: 2 });
  const links = {
    phase: "voting",
    likes_limit: 5,
    items: [
      {
        ornament_number: 1,
        activated: true,
        submitted: true,
        revoked: false,
        surname: "Иванов",
        first_name: "Иван",
        avatar_filename: null,
        created_at: 1,
        activated_at: 2,
        entry_count: 4,
        last_entry_at: 3,
        likes_given: 2,
        token: "stable-token-one"
      },
      {
        ornament_number: 2,
        activated: true,
        submitted: true,
        revoked: false,
        surname: "Петрова",
        first_name: "Анна",
        avatar_filename: null,
        created_at: 1,
        activated_at: 2,
        entry_count: 1,
        last_entry_at: 3,
        likes_given: 1,
        token: "stable-token-two"
      }
    ]
  };

  await page.route("**/api/me", route =>
    route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify(admin) })
  );
  await page.route("**/api/admin/participants", route =>
    route.fulfill({ status: 200, contentType: "application/json", body: "[]" })
  );
  await page.route("**/api/admin/campaigns", route =>
    route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify([campaign]) })
  );
  await page.route("**/api/admin/campaigns/phase-campaign/participants", route =>
    route.fulfill({ status: 200, contentType: "application/json", body: "[]" })
  );
  await page.route("**/api/admin/campaigns/phase-campaign/links", route =>
    route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify(links) })
  );

  await page.goto("/#/admin");
  const card = page.locator("[data-testid=admin-item]").filter({ hasText: campaign.name });
  await card.getByRole("button", { name: "Участники и приглашения" }).click();
  await page.getByRole("tab", { name: "Ссылки" }).click();

  const linksPage = page.getByTestId("admin-links-page");
  await expect(linksPage).toBeVisible();
  const first = linksPage.locator('[data-testid="admin-link-row"][data-slot="1"]');
  await expect(first).toContainText("Иванов Иван");
  await expect(first).toContainText("4");
  await expect(first).toContainText("2 из 5");
  await expect(first.getByRole("button", { name: "Скопировать ссылку: Иванов Иван" })).toBeEnabled();
  await expect(linksPage.locator('[data-testid="admin-link-row"]')).toHaveCount(2);
  await expect(linksPage.getByRole("button", { name: "Скачать ссылки CSV" })).toBeVisible();
});


test("admin writing stage keeps participant avatars at the left edge of the participant cell", async ({ page }) => {
  const campaign = phaseCampaign({ phase: "writing", participant_count: 2 });
  const participants = [1, 2].map(number => ({
    ornament_number: number,
    activated: true,
    submitted: false,
    revoked: false,
    online: false,
    filling: false,
    display_name: number === 1 ? "Иван" : "Анна",
    surname: number === 1 ? "Иванов" : "Петрова",
    first_name: number === 1 ? "Иван" : "Анна",
    avatar_filename: null,
    created_at: 1,
    used_at: 2,
    like_count: 0
  }));

  await page.route("**/api/me", route =>
    route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify(admin) })
  );
  await page.route("**/api/admin/participants", route =>
    route.fulfill({ status: 200, contentType: "application/json", body: "[]" })
  );
  await page.route("**/api/admin/campaigns", route =>
    route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify([campaign]) })
  );
  await page.route("**/api/admin/campaigns/phase-campaign/participants", route =>
    route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify(participants) })
  );

  await page.goto("/#/admin");
  const card = page.locator("[data-testid=admin-item]").filter({ hasText: campaign.name });
  await card.getByRole("button", { name: "Участники и приглашения" }).click();

  for (const label of ["Иванов Иван", "Петрова Анна"]) {
    const avatar = page.getByLabel(label, { exact: true });
    await expect(avatar).toBeVisible();
    const cell = avatar.locator("xpath=ancestor::td[1]");
    const [avatarBox, cellBox] = await Promise.all([avatar.boundingBox(), cell.boundingBox()]);
    // Левый padding ячейки — 14px; `margin: auto` во flex-контейнере сдвинул бы аватар к центру.
    expect(avatarBox.x - cellBox.x).toBeLessThanOrEqual(16);
  }
});

test("admin repeated click keeps selected participants loaded and changing campaign focuses its title", async ({ page }) => {
  const campaigns = [
    {
      id: "campaign-a",
      phase: "writing",
      name: "Первая кампания",
      created_at: 1,
      participant_count: 2,
      submitted_count: 1,
      online_count: 0
    },
    {
      id: "campaign-b",
      phase: "writing",
      name: "Вторая кампания",
      created_at: 2,
      participant_count: 2,
      submitted_count: 0,
      online_count: 0
    }
  ];
  const participantRow = {
    ornament_number: 1,
    activated: true,
    submitted: true,
    revoked: false,
    online: false,
    filling: false,
    display_name: "Иванов Алексей",
    surname: "Иванов",
    first_name: "Алексей",
    avatar_filename: null,
    created_at: 1,
    used_at: 2,
    like_count: 0
  };
  const requests = { "campaign-a": 0, "campaign-b": 0 };

  await page.route("**/api/me", route =>
    route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify(admin) })
  );
  await page.route("**/api/admin/participants", route =>
    route.fulfill({ status: 200, contentType: "application/json", body: "[]" })
  );
  await page.route("**/api/admin/campaigns", route =>
    route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify(campaigns) })
  );
  await page.route("**/api/admin/campaigns/*/participants", route => {
    const id = route.request().url().includes("campaign-a") ? "campaign-a" : "campaign-b";
    requests[id] += 1;
    return route.fulfill({
      status: 200,
      contentType: "application/json",
      body: JSON.stringify([participantRow])
    });
  });

  await page.goto("/#/admin");
  await expect(page.getByText("Иванов Алексей", { exact: true })).toBeVisible();
  // Let the initial admin reconciliation settle before measuring the no-op selection.
  await page.waitForTimeout(250);
  const initialParticipantRequests = requests["campaign-a"];
  expect(initialParticipantRequests).toBeGreaterThan(0);

  const firstCard = page.locator("[data-testid=admin-item]").filter({ hasText: "Первая кампания" }).first();
  await firstCard.getByRole("button", { name: "Участники и приглашения" }).click();

  // Selecting the already active ID must be a no-op: no cleared table and no second request.
  await expect(page.getByText("Иванов Алексей", { exact: true })).toBeVisible();
  await page.waitForTimeout(150);
  expect(requests["campaign-a"]).toBe(initialParticipantRequests);

  const secondCard = page.locator("[data-testid=admin-item]").filter({ hasText: "Вторая кампания" }).first();
  await secondCard.getByRole("button", { name: "Участники и приглашения" }).click();
  const heading = page.getByRole("heading", { name: "Вторая кампания" });
  await expect(heading).toBeFocused();
  await expect.poll(() => requests["campaign-b"]).toBeGreaterThan(0);
});


test("changing invitation fragment during exchange never starts a second POST", async ({ page }) => {
  let calls = 0;
  let release;
  await page.route("**/api/me", route =>
    route.fulfill({ status: 401, contentType: "application/json", body: JSON.stringify({ message: "Требуется авторизация" }) })
  );
  await page.route("**/api/auth/participant/exchange", async route => {
    calls += 1;
    await new Promise(resolve => { release = resolve; });
    return route.fulfill({
      status: 200,
      contentType: "application/json",
      headers: { "set-cookie": "congratis_session=exchange; Path=/; SameSite=Lax" },
      body: JSON.stringify(participant)
    });
  });

  await page.goto("/#invite=first-invitation-token");
  await page.getByTestId("activate-invitation").click();
  await expect.poll(() => calls).toBe(1);
  await page.evaluate(() => { location.hash = "#invite=second-invitation-token"; });
  await expect.poll(() => page.evaluate(() => location.hash)).toBe("#invite=second-invitation-token");
  expect(calls).toBe(1);

  release();
  await expect(page.locator("[data-testid=scene]")).toBeVisible();
  expect(calls).toBe(1);
  await expect.poll(() => page.evaluate(() => location.hash)).toBe("");
});

test("failed invitation with an existing session remains available for retry", async ({ page }) => {
  await page.route("**/api/me", route =>
    route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify(participant) })
  );
  await page.route("**/api/auth/participant/exchange", route =>
    route.fulfill({
      status: 409,
      contentType: "application/json",
      body: JSON.stringify({ message: "Приглашение недействительно" })
    })
  );

  await page.goto("/");
  await expect(page.locator("[data-testid=scene]")).toBeVisible();
  await page.evaluate(() => { location.hash = "#invite=bad-invitation-token"; });
  await page.getByTestId("activate-invitation").click();

  await expect(page.getByText(/Не удалось войти по приглашению/)).toBeVisible();
  await expect(page.getByTestId("activate-invitation")).toBeVisible();
  await expect.poll(() => page.evaluate(() => location.hash)).toBe("#invite=bad-invitation-token");
});

test("navigation during invitation exchange is not overwritten when the POST completes", async ({ page }) => {
  let release;
  await page.route("**/api/me", route =>
    route.fulfill({ status: 401, contentType: "application/json", body: JSON.stringify({ message: "Требуется авторизация" }) })
  );
  await page.route("**/api/auth/participant/exchange", async route => {
    await new Promise(resolve => { release = resolve; });
    return route.fulfill({
      status: 200,
      contentType: "application/json",
      headers: { "set-cookie": "congratis_session=exchange; Path=/; SameSite=Lax" },
      body: JSON.stringify(participant)
    });
  });

  await page.goto("/#invite=one-invitation-token");
  await page.getByTestId("activate-invitation").click();
  await expect.poll(() => typeof release).toBe("function");
  await page.evaluate(() => { location.hash = "#/home"; });
  release();

  await expect(page.locator("[data-testid=scene]")).toBeVisible();
  await expect.poll(() => page.evaluate(() => location.hash)).toBe("#/home");
});

test("admin login completing during invitation exchange reconciles the final cookie with /api/me", async ({ page }) => {
  let releaseLogin;
  let releaseExchange;
  let exchangeCalls = 0;
  let meCalls = 0;
  let adminCampaignCalls = 0;
  await page.route("**/api/me", route => {
    meCalls += 1;
    return meCalls === 1
      ? route.fulfill({ status: 401, contentType: "application/json", body: JSON.stringify({ message: "Требуется авторизация" }) })
      : route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify(participant) });
  });
  await page.route("**/api/admin/campaigns", async route => {
    adminCampaignCalls += 1;
    return route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify([]) });
  });
  await page.route("**/api/auth/admin/login", async route => {
    await new Promise(resolve => { releaseLogin = resolve; });
    return route.fulfill({
      status: 200,
      contentType: "application/json",
      headers: { "set-cookie": "congratis_session=admin; Path=/; SameSite=Lax" },
      body: JSON.stringify(admin)
    });
  });
  await page.route("**/api/auth/participant/exchange", async route => {
    exchangeCalls += 1;
    await new Promise(resolve => { releaseExchange = resolve; });
    return route.fulfill({
      status: 200,
      contentType: "application/json",
      headers: { "set-cookie": "congratis_session=participant; Path=/; SameSite=Lax" },
      body: JSON.stringify(admin)
    });
  });

  await page.goto("/#/admin");
  await page.getByRole("textbox", { name: "Логин" }).fill("admin");
  await page.getByPlaceholder("Пароль администратора").fill("secret");
  await page.getByRole("button", { name: "Войти" }).click();
  await expect.poll(() => typeof releaseLogin).toBe("function");

  await page.evaluate(() => { location.hash = "#invite=invitation-token"; });
  await page.getByTestId("activate-invitation").click();
  await expect.poll(() => exchangeCalls).toBe(1);
  releaseLogin();
  await page.waitForResponse(response => response.url().includes("/api/auth/admin/login"));
  await page.waitForTimeout(50);
  releaseExchange();

  await expect(page.locator("[data-testid=scene]")).toBeVisible();
  expect(exchangeCalls).toBe(1);
  // /api/me, not the overlapping login or exchange body, selects the final role.
  await expect.poll(() => adminCampaignCalls).toBe(0);
});


test("401 from a previous-session request is ignored during invitation exchange", async ({ page }) => {
  let releaseGreetings;
  let releaseExchange;
  let exchangeCalls = 0;
  let greetingCalls = 0;

  await page.route("**/api/me", route =>
    route.fulfill({
      status: 200,
      contentType: "application/json",
      body: JSON.stringify(participant)
    })
  );
  await page.route("**/api/greetings", async route => {
    greetingCalls += 1;
    if (greetingCalls === 1) {
      await new Promise(resolve => { releaseGreetings = resolve; });
      return route.fulfill({
        status: 401,
        contentType: "application/json",
        body: JSON.stringify({ message: "Сессия истекла" })
      });
    }
    return route.fulfill({
      status: 200,
      contentType: "application/json",
      body: JSON.stringify({ phase: "greeting", greetings: [] })
    });
  });
  await page.route("**/api/auth/participant/exchange", async route => {
    exchangeCalls += 1;
    await new Promise(resolve => { releaseExchange = resolve; });
    return route.fulfill({
      status: 409,
      contentType: "application/json",
      body: JSON.stringify({ message: "Приглашение недействительно" })
    });
  });

  await page.goto("/");
  await expect(page.locator("[data-testid=scene]")).toBeVisible();
  await expect.poll(() => typeof releaseGreetings).toBe("function");

  await page.evaluate(() => { location.hash = "#invite=overlapping-invitation-token"; });
  await page.getByTestId("activate-invitation").click();
  await expect.poll(() => exchangeCalls).toBe(1);
  releaseGreetings();
  await expect.poll(() => greetingCalls).toBeGreaterThanOrEqual(1);
  await expect(page.getByText("Сессия истекла")).toHaveCount(0);

  releaseExchange();
  // A failed exchange preserves the previous session but intentionally keeps
  // the invitation confirmation route mounted so the participant can retry.
  // Wait for the exchange state to settle rather than asserting its note text.
  await expect(page.getByTestId("activate-invitation")).toBeEnabled();
  await expect(page.getByText("Сессия истекла")).toHaveCount(0);
});

test("SessionReplaced from the previous SSE connection is ignored during invitation exchange", async ({ page }) => {
  let releaseEvents;
  let releaseExchange;
  let exchangeCalls = 0;
  let meCalls = 0;

  await page.route("**/api/me", route => {
    meCalls += 1;
    return meCalls === 1
      ? route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify(participant) })
      : route.fulfill({
          status: 401,
          contentType: "application/json",
          body: JSON.stringify({ code: "SESSION_REVOKED", message: "Старая сессия отозвана" })
        });
  });
  await page.route("**/api/events", async route => {
    await new Promise(resolve => { releaseEvents = resolve; });
    return route.abort();
  });
  await page.route("**/api/auth/participant/exchange", async route => {
    exchangeCalls += 1;
    await new Promise(resolve => { releaseExchange = resolve; });
    return route.fulfill({
      status: 409,
      contentType: "application/json",
      body: JSON.stringify({ message: "Приглашение недействительно" })
    });
  });

  await page.goto("/");
  await expect(page.locator("[data-testid=scene]")).toBeVisible();
  await expect.poll(() => typeof releaseEvents).toBe("function");

  await page.evaluate(() => { location.hash = "#invite=overlapping-invitation-token"; });
  await page.getByTestId("activate-invitation").click();
  await expect.poll(() => exchangeCalls).toBe(1);
  releaseEvents();
  await expect.poll(() => meCalls).toBe(2);
  await expect(page.getByText("Вы вошли с другого устройства. Откройте свою ссылку ещё раз.")).toHaveCount(0);

  releaseExchange();
  await expect(page.getByText(/Не удалось войти по приглашению/)).toBeVisible();
  await expect(page.getByTestId("activate-invitation")).toBeVisible();
  await expect.poll(() => page.evaluate(() => location.hash)).toBe("#invite=overlapping-invitation-token");
  await expect(page.getByText("Вы вошли с другого устройства. Откройте свою ссылку ещё раз.")).toHaveCount(0);
});


test("logout completing during invitation exchange reconciles the final browser cookie", async ({ page }) => {
  let releaseLogout;
  let releaseExchange;
  let exchangeCalls = 0;
  let meCalls = 0;
  let adminCampaignCalls = 0;

  await page.route("**/api/me", route => {
    meCalls += 1;
    const user = meCalls === 1 ? admin : participant;
    return route.fulfill({
      status: 200,
      contentType: "application/json",
      body: JSON.stringify(user)
    });
  });
  // Keep the initial SSE connection alive: this test isolates the logout/exchange
  // race and must not trigger an independent SSE transport-error probe.
  await mockEventSource(page);
  await page.route("**/api/admin/campaigns", async route => {
    adminCampaignCalls += 1;
    return route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify([]) });
  });
  await page.route("**/api/auth/logout", async route => {
    expect(route.request().method()).toBe("POST");
    expect(route.request().headers()["x-csrf-token"]).toBe("csrf-admin");
    await new Promise(resolve => { releaseLogout = resolve; });
    return route.fulfill({ status: 200, body: "" });
  });
  await page.route("**/api/auth/participant/exchange", async route => {
    exchangeCalls += 1;
    await new Promise(resolve => { releaseExchange = resolve; });
    return route.fulfill({
      status: 200,
      contentType: "application/json",
      headers: { "set-cookie": "congratis_session=participant; Path=/; SameSite=Lax" },
      body: JSON.stringify(participant)
    });
  });

  await page.goto("/#/admin");
  await expect(page.getByRole("button", { name: "Выйти" })).toBeVisible();
  await expect.poll(() => adminCampaignCalls).toBe(1);
  await page.getByRole("button", { name: "Выйти" }).click();
  await expect.poll(() => typeof releaseLogout).toBe("function");

  await page.evaluate(() => { location.hash = "#invite=logout-overlap-token"; });
  await page.getByTestId("activate-invitation").click();
  await expect.poll(() => exchangeCalls).toBe(1);
  releaseLogout();
  await page.waitForResponse(response => response.url().includes("/api/auth/logout"));
  // Let the browser's fetch continuation mark reconcile before exchange completes.
  await page.waitForTimeout(50);
  releaseExchange();

  await expect(page.locator("[data-testid=scene]")).toBeVisible();
  await expect.poll(() => meCalls).toBeGreaterThanOrEqual(2);
  // The participant session must not start admin-only data loading.
  await expect.poll(() => adminCampaignCalls).toBe(1);
});


test("logout without a connection keeps the session, says so, and can be retried", async ({ page }) => {
  await mockEventSource(page);
  await mockParticipantSession(page);
  await page.goto("/#invite=valid-invite-token");
  await page.getByTestId("activate-invitation").click();
  await expect(page.locator("[data-testid=scene]")).toBeVisible();

  // Offline: neither the logout POST nor the reconciling /api/me reaches the server.
  let logoutCalls = 0;
  await page.route("**/api/auth/logout", route => { logoutCalls += 1; return route.abort(); });
  await page.route("**/api/me", route => route.abort());

  const logoutButton = page.getByRole("button", { name: "Выйти" });
  await logoutButton.click();

  // Still signed in, and told plainly that the logout did not happen.
  await expect(page.getByText("Выход не выполнен.").first()).toBeVisible();
  await expect(page.locator("[data-testid=scene]")).toBeVisible();
  await expect(logoutButton).toBeEnabled();
  expect(logoutCalls).toBe(1);

  // The connection is back: the same button now completes the logout.
  await page.route("**/api/auth/logout", route => { logoutCalls += 1; return route.fulfill({ status: 204, body: "" }); });
  await logoutButton.click();
  await expect(page.getByRole("textbox", { name: "Ссылка или код приглашения" })).toBeVisible();
  expect(logoutCalls).toBe(2);
});

test("logout in flight disables the button so it cannot be sent twice", async ({ page }) => {
  await mockEventSource(page);
  await mockParticipantSession(page);
  await page.goto("/#invite=valid-invite-token");
  await page.getByTestId("activate-invitation").click();
  await expect(page.locator("[data-testid=scene]")).toBeVisible();

  let logoutCalls = 0;
  let releaseLogout;
  await page.route("**/api/auth/logout", async route => {
    logoutCalls += 1;
    await new Promise(resolve => { releaseLogout = resolve; });
    return route.fulfill({ status: 204, body: "" });
  });

  const logoutButton = page.getByRole("button", { name: "Выйти" });
  await logoutButton.click();
  await expect(logoutButton).toBeDisabled();
  await expect.poll(() => typeof releaseLogout).toBe("function");
  expect(logoutCalls).toBe(1);

  releaseLogout();
  await expect(page.getByRole("textbox", { name: "Ссылка или код приглашения" })).toBeVisible();
  expect(logoutCalls).toBe(1);
});


test("expired submission session returns to sign-in and says why", async ({ page }) => {
  await mockParticipantSession(page);
  await page.route("**/api/campaign", route => route.fulfill({
    status: 200,
    contentType: "application/json",
    body: JSON.stringify({ phase: "writing", participant_count: 20, submitted_count: 0, campaign_name: "Зимняя кампания" })
  }));
  await page.route("**/api/greetings", route => {
    if (route.request().method() === "GET") {
      return route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify(writingResponse([])) });
    }
    return route.fulfill({
      status: 401,
      contentType: "application/json",
      body: JSON.stringify({ message: "Сессия истекла. Войдите снова." })
    });
  });

  await page.goto("/#invite=valid-invite-token");
  await page.getByTestId("activate-invitation").click();
  await page.getByRole("button", { name: "Написать поздравление" }).click();
  await page.getByPlaceholder("Твоя фамилия").fill("Иванов");
  await page.getByPlaceholder("Твоё имя").fill("Иван");
  await page.getByPlaceholder("Пусть в новом году...").fill("Счастья и добра!");
  await page.getByRole("button", { name: "Опубликовать" }).click();

  // One outcome for every confirmed-dead session: the sign-in screen, with the reason.
  await expect(page.getByRole("textbox", { name: "Ссылка или код приглашения" })).toBeVisible();
  await expect(page.getByText("Сессия истекла. Войдите снова.")).toBeVisible();
  await expect(page.getByPlaceholder("Твоя фамилия")).toHaveCount(0);
});

test("expired voting session returns to sign-in and says why", async ({ page }) => {
  await mockEventSource(page);
  await mockParticipantSession(page);
  await page.route("**/api/campaign", route => route.fulfill({
    status: 200,
    contentType: "application/json",
    body: JSON.stringify({ phase: "voting", participant_count: 20, submitted_count: 4, campaign_name: "Зимняя кампания" })
  }));
  await page.route("**/api/greetings", route => {
    if (route.request().method() === "GET") {
      return route.fulfill({
        status: 200,
        contentType: "application/json",
        body: JSON.stringify(votingResponse([
        {
          id: "10000000-0000-4000-8000-000000000002",
          ornament_number: 2,
          message: "Мира и добра!",
          is_mine: false,
          liked_by_me: false,
          can_like: true
        },
        {
          id: "10000000-0000-4000-8000-000000000003",
          ornament_number: 3,
          message: "Больше радостных встреч!",
          is_mine: false,
          liked_by_me: false,
          can_like: true
        },
        {
          id: "10000000-0000-4000-8000-000000000004",
          ornament_number: 4,
          message: "Здоровья всей семье!",
          is_mine: false,
          liked_by_me: false,
          can_like: true
        }
      ]))
      });
    }
    return route.continue();
  });
  await page.route("**/api/greetings/*/like", route => route.fulfill({
    status: 401,
    contentType: "application/json",
    body: JSON.stringify({ message: "Сессия истекла. Войдите снова." })
  }));

  await page.goto("/#invite=valid-invite-token");
  await page.getByTestId("activate-invitation").click();
  await expect(page.locator("[data-testid=voting-panel]")).toBeVisible();
  await page.waitForFunction(() => window.__congratisErrorListenerReady === true);
  const likeButton = page.getByTestId("voting-like").first();
  await expect(likeButton).toBeEnabled();
  await likeButton.click();

  await expect(page.getByRole("textbox", { name: "Ссылка или код приглашения" })).toBeVisible();
  await expect(page.getByText("Сессия истекла. Войдите снова.")).toBeVisible();
  await expect(page.getByTestId("voting-like")).toHaveCount(0);
});

// One browser has one cookie, so one active identity, however many tabs are open. This fake
// server mirrors that: a single `active` identity shared by every page of the context, changed
// only by a successful sign-in or logout, exactly as the real `Set-Cookie` is.
async function mockSharedBrowser(context, { initial = null } = {}) {
  const participants = {
    "token-a": { subject_id: "1", role: "participant", csrf_token: "csrf-a" },
    "token-b": { subject_id: "2", role: "participant", csrf_token: "csrf-b" }
  };
  const browser = { active: initial, exchanges: [] };
  const json = (route, body, status = 200) =>
    route.fulfill({ status, contentType: "application/json", body: JSON.stringify(body) });

  await context.route("**/api/me", route =>
    browser.active ? json(route, browser.active) : json(route, { message: "Требуется авторизация" }, 401));
  await context.route("**/api/auth/participant/exchange", route => {
    const { token } = route.request().postDataJSON();
    const user = participants[token];
    if (!user) return json(route, { message: "Приглашение отозвано или недействительно" }, 404);
    browser.active = user;
    browser.exchanges.push(token);
    return json(route, user);
  });
  await context.route("**/api/auth/logout", route => {
    browser.active = null;
    return route.fulfill({ status: 204, body: "" });
  });
  await context.route("**/api/events", route =>
    route.fulfill({ status: 200, contentType: "text/event-stream", body: "retry: 60000\n: connected\n\n" }));
  await context.route("**/api/campaign", route =>
    json(route, { phase: "presentation", participant_count: 20, submitted_count: 0, campaign_name: "Зимняя кампания" }));
  await context.route("**/api/greetings", route => json(route, presentationResponse([])));
  await context.route("**/api/activity", route => json(route, { submitted_count: 0, items: [] }));
  await context.route("**/api/leaderboard", route => json(route, []));
  await context.route("**/api/admin/campaigns", route => json(route, []));
  await context.route("**/api/admin/campaigns/*/participants", route => json(route, []));
  return browser;
}

async function expectShowsParticipant(tab, number) {
  await expect(tab.getByText(`Твой шар №${number}`)).toBeVisible();
  // Nothing of the previous identity survives the switch.
  for (const other of [1, 2].filter(candidate => candidate !== number)) {
    await expect(tab.getByText(`Твой шар №${other}`)).toHaveCount(0);
  }
}

test("signing in as someone else in one tab switches every tab of the browser, with no reload", async ({ context }) => {
  const browser = await mockSharedBrowser(context, { initial: admin });

  // Tab 1: the admin. Tab 2: participant A's link. Tab 3: participant B's link.
  const adminTab = await context.newPage();
  const tabA = await context.newPage();
  const tabB = await context.newPage();
  await adminTab.goto("/#/admin");
  await tabA.goto("/#invite=token-a");
  await tabB.goto("/#invite=token-b");
  await expect(adminTab.locator("[data-testid=scene]")).toHaveCount(0);
  await expect(adminTab.getByRole("textbox", { name: "Логин" })).toHaveCount(0);
  await expect(tabA.getByTestId("activate-invitation")).toBeVisible();
  await expect(tabB.getByTestId("activate-invitation")).toBeVisible();

  // 1. Participant A signs in: the admin tab and the unconfirmed link of B follow the cookie.
  await tabA.getByTestId("activate-invitation").click();
  for (const tab of [tabA, adminTab, tabB]) {
    await expectShowsParticipant(tab, 1);
  }
  await expect.poll(() => adminTab.evaluate(() => location.hash)).not.toContain("/admin");
  await expect.poll(() => tabB.evaluate(() => location.hash)).toBe("");

  // 2. B's link, opened in a new tab: restoring the session must not skip the confirmation.
  const newTab = await context.newPage();
  await newTab.goto("/#invite=token-b");
  await expect(newTab.getByTestId("activate-invitation")).toBeVisible();
  await newTab.getByTestId("activate-invitation").click();
  for (const tab of [newTab, tabA, tabB, adminTab]) {
    await expectShowsParticipant(tab, 2);
  }

  // 3. Back to A's link, which is already activated: every tab returns to A.
  await newTab.evaluate(() => { location.hash = "#invite=token-a"; });
  await newTab.getByTestId("activate-invitation").click();
  for (const tab of [newTab, tabA, tabB, adminTab]) {
    await expectShowsParticipant(tab, 1);
  }
  expect(browser.exchanges).toEqual(["token-a", "token-b", "token-a"]);
});

test("a tab that only reacts to another tab's sign-in never signs in again itself", async ({ context }) => {
  const browser = await mockSharedBrowser(context);
  const first = await context.newPage();
  const second = await context.newPage();
  await first.goto("/#invite=token-a");
  await second.goto("/");
  await expect(second.getByTestId("guest-scene")).toBeVisible();

  await first.getByTestId("activate-invitation").click();
  await expectShowsParticipant(first, 1);
  await expectShowsParticipant(second, 1);
  // The echo guard: reacting is a read, never a second exchange or a second announcement.
  await first.waitForTimeout(300);
  expect(browser.exchanges).toEqual(["token-a"]);
});

test("logging out in one tab signs every tab of the browser out", async ({ context }) => {
  await mockSharedBrowser(context, { initial: { subject_id: "1", role: "participant", csrf_token: "csrf-a" } });
  const first = await context.newPage();
  const second = await context.newPage();
  await first.goto("/");
  await second.goto("/");
  await expectShowsParticipant(first, 1);
  await expectShowsParticipant(second, 1);

  await first.getByRole("button", { name: "Выйти" }).click();
  await expect(first.getByTestId("guest-scene")).toBeVisible();
  await expect(second.locator("[data-testid=scene]")).toHaveCount(0);
  await expect(second.getByTestId("guest-scene")).toBeVisible();
});

// --- Cross-tab identity: no BroadcastChannel, and concurrent reconciliation sources ---------------

const participantA = { subject_id: "1", role: "participant", csrf_token: "csrf-a" };
const participantB = { subject_id: "2", role: "participant", csrf_token: "csrf-b" };

// The wire protocol of the tabs (web/src/realtime/tabs.rs), so a test can announce a cookie
// change exactly as a tab does, without going through the UI of the tab that "changed" it.
function announceIdentityChange(page) {
  return page.evaluate(() => new BroadcastChannel("congratis.identity").postMessage("identity_changed"));
}

// Holds chosen /api/me answers in flight. The body is fixed when the request reaches the fake
// server (what the cookie was at that moment), the response is released later: the shape of a
// slow answer that is overtaken by a newer one. Registered after `mockSharedBrowser`, so it wins.
async function controlMeReads(context, browser) {
  const held = [];
  let holdNext = 0;
  await context.route("**/api/me", async route => {
    const seen = browser.active;
    if (holdNext > 0) {
      holdNext -= 1;
      await new Promise(release => held.push(release));
    }
    return seen
      ? route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify(seen) })
      : route.fulfill({ status: 401, contentType: "application/json", body: JSON.stringify({ message: "Требуется авторизация" }) });
  });
  return {
    holdNext: (count = 1) => { holdNext = count; },
    heldCount: () => held.length,
    releaseAll: () => held.splice(0).forEach(release => release()),
  };
}

test("without BroadcastChannel the tabs still follow each other through localStorage", async ({ context }) => {
  // `new BroadcastChannel(...)` throws in the app, as in a browser that lacks or forbids it.
  await context.addInitScript(() => { delete window.BroadcastChannel; });
  const browser = await mockSharedBrowser(context);
  const first = await context.newPage();
  const second = await context.newPage();
  await first.goto("/#invite=token-a");
  await second.goto("/");
  await expect(second.getByTestId("guest-scene")).toBeVisible();

  await first.getByTestId("activate-invitation").click();
  await expectShowsParticipant(first, 1);
  await expectShowsParticipant(second, 1);
  // The announcement is a bare fact: no user and no token in the stored value.
  const stored = await first.evaluate(() => localStorage.getItem("congratis.identity.changed"));
  expect(stored).not.toBeNull();
  expect(stored).not.toContain("csrf");
  expect(stored).not.toContain("subject");
  // A `storage` event never reaches the writer, and the reader only reads: one exchange.
  await first.waitForTimeout(300);
  expect(browser.exchanges).toEqual(["token-a"]);

  await first.getByRole("button", { name: "Выйти" }).click();
  await expect(first.getByTestId("guest-scene")).toBeVisible();
  await expect(second.getByTestId("guest-scene")).toBeVisible();
});

test("without BroadcastChannel and without localStorage nothing breaks, the other paths remain", async ({ context }) => {
  await context.addInitScript(() => {
    delete window.BroadcastChannel;
    Object.defineProperty(window, "localStorage", { get() { throw new DOMException("denied", "SecurityError"); } });
  });
  await mockSharedBrowser(context);
  const page = await context.newPage();
  await page.goto("/#invite=token-a");
  await page.getByTestId("activate-invitation").click();
  await expectShowsParticipant(page, 1);
});

test("a slow /api/me cannot bring back an identity that a newer read already found gone", async ({ context }) => {
  const browser = await mockSharedBrowser(context, { initial: participantA });
  const me = await controlMeReads(context, browser);
  const watcher = await context.newPage();
  const actor = await context.newPage();
  await mockEventSource(watcher);
  await mockEventSource(actor);
  await watcher.goto("/");
  await actor.goto("/#invite=token-b");
  await expectShowsParticipant(watcher, 1);
  await expect(actor.getByTestId("activate-invitation")).toBeVisible();

  // Source 1, the announcement: the actor signs in as B; the watcher's read of that is held.
  me.holdNext(1);
  await actor.getByTestId("activate-invitation").click();
  await expect.poll(() => me.heldCount()).toBe(1);

  // Source 2, the stream: the watcher's SSE drops, its probe reads /api/me at once and sees B.
  await watcher.evaluate(() => window.__emitCongratisEvent("error"));
  await expectShowsParticipant(watcher, 2);

  // Source 1 again, a newer announcement: B signs out. The cookie is gone.
  await actor.getByRole("button", { name: "Выйти" }).click();
  await expect(watcher.getByTestId("guest-scene")).toBeVisible();

  // Only now does the old answer ("B") reach the watcher. It must change nothing.
  me.releaseAll();
  await watcher.waitForTimeout(300);
  await expect(watcher.getByTestId("guest-scene")).toBeVisible();
  await expect(watcher.getByText(/Твой шар №/)).toHaveCount(0);
});

for (const transport of ["BroadcastChannel", "storage"]) {
  test(`overlapping sign-in, sign-out and stream errors end on the cookie's last identity (${transport})`, async ({ context }) => {
    if (transport === "storage") {
      await context.addInitScript(() => { delete window.BroadcastChannel; });
    }
    const browser = await mockSharedBrowser(context, { initial: participantA });
    const me = await controlMeReads(context, browser);
    const watcher = await context.newPage();
    const actor = await context.newPage();
    await mockEventSource(watcher);
    await watcher.goto("/");
    await actor.goto("/");
    await expectShowsParticipant(watcher, 1);

    // Announce as another tab would: through the page's own transport.
    const announce = transport === "BroadcastChannel"
      ? () => announceIdentityChange(actor)
      : () => actor.evaluate(() => localStorage.setItem("congratis.identity.changed", `${Date.now()}:${Math.random()}`));

    // A -> B, with the watcher's read held; B -> nobody; nobody -> B again (a new session),
    // each announced, with stream errors interleaved. The last cookie is B.
    me.holdNext(1);
    browser.active = participantB;
    await announce();
    await expect.poll(() => me.heldCount()).toBe(1);
    await watcher.evaluate(() => window.__emitCongratisEvent("error"));
    browser.active = null;
    await announce();
    await watcher.evaluate(() => window.__emitCongratisEvent("error"));
    browser.active = { ...participantB, csrf_token: "csrf-b-2" };
    await announce();
    me.releaseAll();

    await expectShowsParticipant(watcher, 2);
    // No later read changes it back: settled means settled.
    await watcher.waitForTimeout(300);
    await expectShowsParticipant(watcher, 2);

    // And the other way round: the last event is the sign-out.
    me.holdNext(1);
    browser.active = participantA;
    await announce();
    await expect.poll(() => me.heldCount()).toBe(1);
    browser.active = null;
    await announce();
    me.releaseAll();
    await expect(watcher.getByTestId("guest-scene")).toBeVisible();
    await watcher.waitForTimeout(300);
    await expect(watcher.getByTestId("guest-scene")).toBeVisible();
  });
}

// ---------------------------------------------------------------------------
// Поведение шаров ёлки по фазам (согласованная таблица):
//   Writing      — свой пустой открывает форму, свободные шары с «+», легенда видна.
//   Voting       — шары без подписей, легенда видна, форма недоступна.
//   Presentation — свой пустой шар инертен (форма не открывается), легенда скрыта.
// ---------------------------------------------------------------------------

async function openParticipantInPhase(page, phase, { events = false } = {}) {
  if (events) await mockEventSource(page);
  await mockParticipantSession(page);
  const state = { phase };
  const votingItems = [
    { id: "40000000-0000-4000-8000-000000000001", ornament_number: 1, message: "Мира и добра!", is_mine: false, liked_by_me: false, can_like: true },
    { id: "40000000-0000-4000-8000-000000000002", ornament_number: 2, message: "Счастья!", is_mine: true, liked_by_me: false, can_like: false },
    { id: "40000000-0000-4000-8000-000000000003", ornament_number: 3, message: "Радости!", is_mine: false, liked_by_me: false, can_like: true }
  ];
  await page.route("**/api/campaign", route => route.fulfill({
    status: 200,
    contentType: "application/json",
    body: JSON.stringify({ phase: state.phase, participant_count: 20, submitted_count: 3, campaign_name: "Зимняя кампания" })
  }));
  await page.route("**/api/greetings", route => route.fulfill({
    status: 200,
    contentType: "application/json",
    body: JSON.stringify(state.phase === "writing"
      ? writingResponse([])
      : state.phase === "voting"
        ? votingResponse(votingItems)
        : presentationResponse([]))
  }));
  await page.goto("/#invite=valid-invite-token");
  await page.getByTestId("activate-invitation").click();
  await expect(page.locator(`main[data-phase=${phase}]`)).toBeVisible();
  return state;
}

test("tree rules / Writing: legend and free-ornament markers are visible, own ornament opens the form", async ({ page }) => {
  await openParticipantInPhase(page, "writing");
  await expect(page.getByRole("group", { name: "Обозначения на ёлке" })).toContainText("Нажмите на свой шар, чтобы добавить пожелание");
  await expect(page.getByTestId("ornament-2")).toHaveText("+");
  await expect(page.getByTestId("ornament-1")).toHaveText("вы");
  await page.getByTestId("ornament-1").click();
  await expect(page.getByRole("heading", { name: "Добавь своё пожелание" })).toBeVisible();
});

test("tree rules / Voting: legend is visible, ornaments carry no markers and no form opens", async ({ page }) => {
  await openParticipantInPhase(page, "voting");
  await expect(page.getByRole("group", { name: "Обозначения на ёлке" })).toContainText("Нажмите на пожелание");
  await expect(page.getByTestId("ornament-4")).toHaveText("");
  await page.getByTestId("ornament-4").click();
  await expect(page.locator("#submission-dialog")).toHaveCount(0);
});

test("tree rules / Presentation: legend is hidden and the own empty ornament never opens the form", async ({ page }) => {
  await openParticipantInPhase(page, "presentation");
  await expect(page.getByRole("group", { name: "Обозначения на ёлке" })).toHaveCount(0);
  await expect(page.getByTestId("ornament-2")).toHaveText("");

  // Чужой пустой шар: ничего не происходит, даже заметки.
  await page.getByTestId("ornament-2").click();
  await expect(page.getByText("Этот шар пока свободен")).toHaveCount(0);
  await expect(page.locator("#submission-dialog")).toHaveCount(0);

  // Свой пустой шар: форма не открывается, участник видит причину.
  await page.getByTestId("ornament-1").click();
  await expect(page.getByText("Приём поздравлений завершён")).toBeVisible();
  await expect(page.getByRole("heading", { name: "Добавь своё пожелание" })).toHaveCount(0);
  await expect(page.locator("#submission-dialog")).toHaveCount(0);
});

test("tree rules / an open submission form is closed when the phase leaves Writing", async ({ page }) => {
  const state = await openParticipantInPhase(page, "writing", { events: true });
  await page.getByTestId("ornament-1").click();
  await expect(page.getByRole("heading", { name: "Добавь своё пожелание" })).toBeVisible();

  await page.waitForFunction(() => window.__hasCongratisEventListener("phase_changed"));
  state.phase = "presentation";
  await page.evaluate(() => window.__emitCongratisEvent("phase_changed"));

  await expect(page.locator("main[data-phase=presentation]")).toBeVisible();
  await expect(page.locator("#submission-dialog")).toHaveCount(0);
  await expect(page.getByText("Приём поздравлений завершён")).toBeVisible();
});

test("scrollbar: one global narrow gold style, standard scrollbar properties do not override it in Chromium", async ({ page, browserName }) => {
  test.skip(browserName !== "chromium", "::-webkit-scrollbar styling is verified in Chromium only");
  await page.goto("/");
  // Любой scrollbar-width/scrollbar-color вне @supports-ветки Firefox отключает
  // ::-webkit-scrollbar (и отступы дорожки от скруглённых углов) в Chromium 121+.
  const standard = await page.evaluate(() => {
    const style = getComputedStyle(document.documentElement);
    return { width: style.scrollbarWidth, color: style.scrollbarColor };
  });
  expect(standard).toEqual({ width: "auto", color: "auto" });
  // Chromium does not expose scrollbar pseudo-element margins through getComputedStyle.
  // Inspect the injected CSSOM rule instead: this verifies the actual vertical-track contract.
  const track = await page.evaluate(() => {
    const matches = [];
    const visit = rules => {
      for (const rule of rules) {
        if (rule.selectorText?.includes("::-webkit-scrollbar-track:vertical")) {
          matches.push({
            top: rule.style.marginTop,
            bottom: rule.style.marginBottom
          });
        }
        if (rule.cssRules) visit(rule.cssRules);
      }
    };
    for (const sheet of document.styleSheets) {
      try { visit(sheet.cssRules); } catch { /* Ignore inaccessible external stylesheets. */ }
    }
    return matches;
  });
  expect(track).toContainEqual({ top: "24px", bottom: "24px" });
});
