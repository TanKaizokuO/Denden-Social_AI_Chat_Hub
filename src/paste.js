// WebKitGTK gives a page nothing when an image or a file is pasted. This asks
// the app for it, then pastes again with the files in place. It runs in a
// script world of its own, so the page itself can neither see nor call this.
addEventListener('paste', async event => {
    const old = event.clipboardData;
    if (!event.isTrusted || !old || old.files.length) return;
    const types = [...old.types];
    // WebKit names a list of files, but hides what is in it.
    const hidesFiles = types.includes('text/uri-list') && !old.getData('text/uri-list');
    if (types.includes('text/plain') && !hidesFiles) return;

    const target = event.composedPath()[0];
    const data = new DataTransfer();
    for (const type of types) {
        const value = old.getData(type);
        if (value) data.setData(type, value);
    }
    event.preventDefault();
    event.stopImmediatePropagation();

    // Flat list: text, then name, type and contents of each file.
    const [text, ...files] = await webkit.messageHandlers.paste.postMessage(null);
    if (text) data.setData('text/plain', text);
    for (let i = 0; i + 2 < files.length; i += 3) {
        data.items.add(new File([Uint8Array.fromBase64(files[i + 2])], files[i], { type: files[i + 1] }));
    }
    if (data.types.length) {
        target.dispatchEvent(new ClipboardEvent('paste', {
            clipboardData: data, bubbles: true, cancelable: true, composed: true,
        }));
    }
}, true);
