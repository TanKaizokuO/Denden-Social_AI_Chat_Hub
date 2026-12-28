// Apple's web view has no notifications. This gives a page the usual interface
// and hands title and text to the app, which decides whether to show them.
{
    const send = (title, options) =>
        webkit.messageHandlers.note.postMessage([String(title), String(options?.body ?? '')]);

    window.Notification = class Notification extends EventTarget {
        static permission = 'granted';
        static maxActions = 0;
        static async requestPermission(done) {
            done?.('granted');
            return 'granted';
        }
        onclick = null;
        onshow = null;
        onclose = null;
        onerror = null;
        constructor(title, options = {}) {
            super();
            this.title = String(title);
            this.body = String(options.body ?? '');
            this.tag = String(options.tag ?? '');
            this.icon = String(options.icon ?? '');
            this.data = options.data ?? null;
            send(title, options);
            setTimeout(() => this.#tell('show'));
        }
        close() {
            this.#tell('close');
        }
        #tell(type) {
            const event = new Event(type);
            this['on' + type]?.(event);
            this.dispatchEvent(event);
        }
    };
    if (window.ServiceWorkerRegistration) {
        ServiceWorkerRegistration.prototype.showNotification = async (title, options) => send(title, options);
        ServiceWorkerRegistration.prototype.getNotifications = async () => [];
    }
}
