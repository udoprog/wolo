import morphdom from './morphdom-2.7.8.js';

const COPIED_DURATION = 1000;
const NOTICE_DURATION = 5000;
const REFRESH_TIMEOUT = 10000;

/**
 * Copy the text of a node.
 *
 * `navigator.clipboard` is only available over https or on localhost, so fall
 * back to copying a selection.
 *
 * @param {HTMLElement} node
 * @returns {Promise<boolean>} whether the text was copied.
 */
async function copyText(node) {
    if (navigator.clipboard) {
        try {
            await navigator.clipboard.writeText(node.textContent);
            return true;
        } catch (error) {
            console.warn('Clipboard refused, copying a selection instead', error);
        }
    }

    const selection = window.getSelection();

    if (!selection) {
        return false;
    }

    selection.selectAllChildren(node);
    const copied = document.execCommand('copy');
    selection.removeAllRanges();
    return copied;
}

/**
 * @param {MouseEvent} event
 */
async function onClick(event) {
    const button = event.target.closest('.copy');
    const node = button?.previousElementSibling;

    if (!node?.classList.contains('copyable') || !await copyText(node)) {
        return;
    }

    button.classList.add('copied');
    clearTimeout(button.copyTimeout);

    button.copyTimeout = setTimeout(() => {
        button.classList.remove('copied');
    }, COPIED_DURATION);
}

/**
 * Drop the outcome of a wake request from the address bar, so that it isn't
 * shown again when the page is reloaded.
 *
 * @returns {function(): string} the URL to refresh from, which includes the
 * outcome until it has been shown for long enough.
 */
function takeNotice() {
    const initial = window.location.href;
    const until = performance.now() + NOTICE_DURATION;

    const url = new URL(initial);
    url.searchParams.delete('woke');
    url.searchParams.delete('error');
    window.history.replaceState(window.history.state, '', url);

    return () => performance.now() < until ? initial : window.location.href;
}

/**
 * Say that the page is out of date. The row isn't part of what the server
 * renders, so the next good refresh removes it.
 */
function showStale() {
    if (document.getElementById('stale')) {
        return;
    }

    const row = document.createElement('div');
    row.id = 'stale';
    row.className = 'row error';
    row.textContent = 'Out of date: could not refresh';
    document.querySelector('h1')?.after(row);
}

/**
 * @param {string} url
 */
async function refresh(url) {
    const response = await fetch(url, { signal: AbortSignal.timeout(REFRESH_TIMEOUT) });

    if (response.status !== 200) {
        throw new Error(`Unexpected status ${response.status}`);
    }

    const html = await response.text();
    const doc = new DOMParser().parseFromString(html, 'text/html');

    morphdom(document.body, doc.body, {
        onBeforeElUpdated: (from, to) => {
            if (from.classList.contains('copied')) {
                to.classList.add('copied');
            }

            return true;
        },
    });
}

function startRefresh() {
    const interval = parseInt(document.body.getAttribute('data-auto-refresh') || '0');

    if (!interval) {
        return;
    }

    const refreshUrl = takeNotice();

    async function run() {
        try {
            await refresh(refreshUrl());
        } catch (error) {
            console.warn('Failed to refresh', error);
            showStale();
        }

        setTimeout(run, interval);
    }

    setTimeout(run, interval);
}

document.addEventListener('click', onClick);
startRefresh();
