// ponytail: port 1:1 dari 9router src/store/notificationStore.js (Zustand -> Pinia).
import { defineStore } from "pinia";

let idCounter = 0;

export const useNotificationStore = defineStore("notification", {
  state: () => ({ notifications: [] }),
  actions: {
    addNotification(notification) {
      const id = ++idCounter;
      const entry = {
        id,
        type: notification.type || "info",
        message: notification.message,
        title: notification.title || null,
        duration: notification.duration ?? 5000,
        dismissible: notification.dismissible ?? true,
        createdAt: Date.now(),
      };
      this.notifications = [...this.notifications, entry];
      if (entry.duration > 0) {
        setTimeout(() => this.removeNotification(id), entry.duration);
      }
      return id;
    },
    removeNotification(id) {
      this.notifications = this.notifications.filter((n) => n.id !== id);
    },
    clearAll() { this.notifications = []; },
    success(message, title) { return this.addNotification({ type: "success", message, title }); },
    error(message, title) { return this.addNotification({ type: "error", message, title, duration: 8000 }); },
    warning(message, title) { return this.addNotification({ type: "warning", message, title }); },
    info(message, title) { return this.addNotification({ type: "info", message, title }); },
  },
});

export default useNotificationStore;
