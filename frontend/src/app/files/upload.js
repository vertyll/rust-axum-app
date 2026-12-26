// Sends a file the way the back-end allows it: ask for an upload ticket, send the
// bytes to the signed link in it, then confirm, so the back-end checks the stored
// object before the file is listed. The texts come from the form's data attributes,
// already in the reader's language.
for (const form of document.querySelectorAll("form[data-upload]")) {
  form.addEventListener("submit", (event) => {
    event.preventDefault();
    void upload(form);
  });
}

async function upload(form) {
  const input = form.querySelector("input[type=file]");
  const submit = form.querySelector("[type=submit]");
  const progress = form.querySelector("[data-upload-progress]");
  const errorField = form.querySelector("[data-upload-error]");
  const file = input.files[0];
  if (!file) {
    return;
  }
  errorField.hidden = true;
  submit.disabled = true;
  progress.hidden = false;
  progress.value = 0;
  try {
    const ticket = await api("POST", `${form.dataset.api}/upload-tickets`, {
      original_name: file.name,
      mime_type: file.type || "application/octet-stream",
      size: file.size,
    });
    await send(ticket.upload, file, progress);
    await api("PUT", `${form.dataset.api}/${ticket.file.id}/confirmation`);
    window.location.assign(`${form.dataset.files}/${ticket.file.id}`);
  } catch (error) {
    errorField.textContent = message(form, error);
    errorField.hidden = false;
    progress.hidden = true;
    submit.disabled = false;
  }
}

async function api(method, url, body) {
  const headers = { "X-XSRF-TOKEN": csrfToken() };
  if (body) {
    headers["Content-Type"] = "application/json";
  }
  const response = await fetch(url, {
    method,
    headers,
    body: body ? JSON.stringify(body) : undefined,
  });
  const answer = await response.json().catch(() => ({}));
  if (!response.ok) {
    throw answer;
  }
  return answer;
}

// The back-end refuses a change its session authenticates unless the session's
// CSRF token, which it keeps in the XSRF-TOKEN cookie, comes back in a header.
function csrfToken() {
  const cookie = document.cookie.split("; ").find((entry) => entry.startsWith("XSRF-TOKEN="));
  return cookie ? decodeURIComponent(cookie.slice("XSRF-TOKEN=".length)) : "";
}

function send(link, file, progress) {
  return new Promise((resolve, reject) => {
    const request = new XMLHttpRequest();
    request.open(link.method, link.url);
    for (const [name, value] of Object.entries(link.headers)) {
      request.setRequestHeader(name, value);
    }
    request.upload.addEventListener("progress", (event) => {
      if (event.lengthComputable) {
        progress.value = event.loaded / event.total;
      }
    });
    request.addEventListener("load", () =>
      request.status < 300 ? resolve() : reject(new Error(`the storage answered ${request.status}`)),
    );
    request.addEventListener("error", () => reject(new Error("the storage could not be reached")));
    request.send(file);
  });
}

function message(form, problem) {
  const fieldCodes = Object.values(problem.errors ?? {}).flat();
  if (fieldCodes.includes("files.errors.too_large")) {
    const max = problem.args?.size?.max ?? "";
    return form.dataset.tooLarge.replace("{max}", max);
  }
  return form.dataset.failed;
}
