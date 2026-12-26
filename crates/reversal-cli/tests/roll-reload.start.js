// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.

// The page's first question about work underway gets no answer.
{
  const { fetch } = window;
  window.pageFetch = fetch;
  window.fetch = (url, options) => url === "/api/export/status" ? Promise.reject(new TypeError("Load failed")) : fetch(url, options);
}
