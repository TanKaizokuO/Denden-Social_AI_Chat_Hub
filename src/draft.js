// Whether the page holds text that was typed and not sent. Unloading it would lose that text.
(() => {
    const typed = root => [...root.querySelectorAll('*')].some(e => {
        const inner = e.shadowRoot || e.contentDocument;
        return (inner && typed(inner))
            || (e.matches('textarea, [contenteditable]:not([contenteditable=false])')
                && e.getClientRects().length > 0
                && (e.value ?? e.innerText).trim() !== '');
    });
    return typed(document);
})()
