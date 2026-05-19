import { DoubleRatchetSession } from "../utils/doubleRatchet";

export interface Message {
  from: string;
  to: string;
  content: string;
  timestamp: Date;
  isSent: boolean;
}

export interface ChatSession {
  userId: string;
  messages: Message[];
  lastMessage?: Message;
}

export class ChatService {
  private ws: WebSocket | null = null;
  private userId: string | null = null;
  private token: string | null = null;
  private privateKey: CryptoKey | null = null;
  private publicKey: CryptoKey | null = null;
  private ratchetSessions: Record<string, DoubleRatchetSession> = {};
  private chatSessions: Record<string, ChatSession> = {};
  private userRoles: Map<string, "alice" | "bob"> = new Map();
  private keyExchangeInitiators: Set<string> = new Set();
  private onMessageCallback: ((msg: any) => void) | null = null;
  private onStatusChangeCallback: ((status: "disconnected" | "connecting" | "connected") => void) | null = null;
  private isAuthenticated = false;

  constructor() {
    this.loadKeysFromStorage();
  }

  setOnMessageCallback(callback: (msg: any) => void) {
    this.onMessageCallback = callback;
  }

  setOnStatusChangeCallback(callback: (status: "disconnected" | "connecting" | "connected") => void) {
    this.onStatusChangeCallback = callback;
  }

  async generateKeyPair() {
    const stored = this.loadKeysFromStorage();
    if (stored && this.privateKey && this.publicKey) {
      return;
    }

    const keyPair = await crypto.subtle.generateKey(
      {
        name: "ECDH",
        namedCurve: "P-256",
      },
      true,
      ["deriveBits"],
    );
    this.privateKey = keyPair.privateKey;
    this.publicKey = keyPair.publicKey;
    await this.saveKeysToStorage();
  }

  private async importPublicKey(jwk: any): Promise<CryptoKey> {
    return await crypto.subtle.importKey(
      "jwk",
      jwk,
      {
        name: "ECDH",
        namedCurve: "P-256",
      },
      true,
      [],
    );
  }

  async deriveSharedKey(otherPublicKey: CryptoKey, otherUserId: string) {
    if (!this.privateKey) throw new Error("No private key");

    const sharedBits = await crypto.subtle.deriveBits(
      {
        name: "ECDH",
        public: otherPublicKey,
      },
      this.privateKey,
      256,
    );

    if (!this.ratchetSessions[otherUserId]) {
      this.ratchetSessions[otherUserId] = new DoubleRatchetSession();
    }

    const roleKey = `${this.userId}-${otherUserId}`;
    if (!this.userRoles.has(roleKey)) {
      const amIAlice = this.keyExchangeInitiators.has(otherUserId);
      this.keyExchangeInitiators.delete(otherUserId);
      this.userRoles.set(roleKey, amIAlice ? "alice" : "bob");

      if (amIAlice) {
        await this.ratchetSessions[otherUserId].initializeAsAlice(new Uint8Array(sharedBits), otherPublicKey);
      } else {
        await this.ratchetSessions[otherUserId].initializeAsBob(new Uint8Array(sharedBits), {
          privateKey: this.privateKey,
          publicKey: this.publicKey!,
        });
      }
    }

    await this.saveKeysToStorage();
  }

  async connect(userId: string, token: string) {
    this.userId = userId;
    this.token = token;
    this.onStatusChangeCallback?.("connecting");

    await this.generateKeyPair();

    return new Promise<void>((resolve, reject) => {
      this.ws = new WebSocket(`ws://localhost:8080/ws`);

      this.ws.onopen = async () => {
        await this.authenticate();
      };

      this.ws.onmessage = async (event) => {
        const data = JSON.parse(event.data);
        await this.handleMessage(data);
      };

      this.ws.onerror = (error) => {
        console.error("WebSocket error:", error);
        this.onStatusChangeCallback?.("disconnected");
        reject(error);
      };

      this.ws.onclose = () => {
        this.onStatusChangeCallback?.("disconnected");
        this.isAuthenticated = false;
      };
    });
  }

  private async authenticate() {
    if (!this.ws || !this.publicKey) return;

    const publicKeyJwk = await crypto.subtle.exportKey("jwk", this.publicKey);
    const publicKeyStr = JSON.stringify(publicKeyJwk);

    const authMsg = {
      msg_type: "auth",
      token: this.token,
      public_key: publicKeyStr,
    };

    this.ws.send(JSON.stringify(authMsg));
  }

  private async handleMessage(data: any) {
    switch (data.msg_type) {
      case "authenticated":
        this.isAuthenticated = true;
        this.onStatusChangeCallback?.("connected");
        break;

      case "system":
        this.onMessageCallback?.({ type: "system_message", content: data.content });
        break;

      case "public_key":
        if (data.from !== this.userId && data.content) {
          try {
            const jwk = JSON.parse(data.content);
            const theirPublicKey = await this.importPublicKey(jwk);
            await this.deriveSharedKey(theirPublicKey, data.from);
          } catch (error) {
            console.error("处理公钥错误:", error);
          }
        }
        break;

      case "message":
        if (data.from !== this.userId) {
          const decrypted = await this.decryptMessage(data);
          const message: Message = {
            from: data.from,
            to: this.userId!,
            content: decrypted,
            timestamp: new Date(),
            isSent: false,
          };

          if (!this.chatSessions[data.from]) {
            this.chatSessions[data.from] = {
              userId: data.from,
              messages: [],
            };
          }
          this.chatSessions[data.from].messages.push(message);
          this.chatSessions[data.from].lastMessage = message;

          this.onMessageCallback?.({
            type: "new_message",
            message,
            userId: data.from,
          });
        }
        break;

      case "error":
        console.error("服务器错误:", data.content);
        this.onMessageCallback?.({ type: "error", content: data.content });
        break;
    }
  }

  private async decryptMessage(data: any): Promise<string> {
    const { content, iv, pn, n, dh, from } = data;

    if (!this.ratchetSessions[from]) {
      return "[无法解密: 缺少会话]";
    }

    try {
      const header = { ciphertext: content, iv, pn, n, dh };
      const decrypted = await this.ratchetSessions[from].decrypt(header);
      await this.saveKeysToStorage();
      return decrypted;
    } catch (error) {
      console.error("解密错误:", error);
      return "[解密失败]";
    }
  }

  async sendMessage(targetUserId: string, message: string) {
    if (!this.ws || !this.isAuthenticated) {
      throw new Error("未连接");
    }

    if (!this.ratchetSessions[targetUserId]?.initialized || !this.ratchetSessions[targetUserId]?.sendChainKey) {
      this.keyExchangeInitiators.add(targetUserId);

      // Was previously Bob (responder), need to re-init as Alice
      if (this.ratchetSessions[targetUserId]?.initialized && !this.ratchetSessions[targetUserId]?.sendChainKey) {
        this.userRoles.delete(`${this.userId}-${targetUserId}`);
        delete this.ratchetSessions[targetUserId];
      }

      const keyRequest = {
        msg_type: "get_public_key",
        from: this.userId,
        to: targetUserId,
        content: null,
        iv: null,
      };
      this.ws.send(JSON.stringify(keyRequest));

      await new Promise<void>((resolve) => {
        const check = setInterval(() => {
          if (this.ratchetSessions[targetUserId]?.initialized) {
            clearInterval(check);
            resolve();
          }
        }, 50);

        setTimeout(() => {
          clearInterval(check);
          resolve();
        }, 3000);
      });

      if (!this.ratchetSessions[targetUserId]?.initialized) {
        throw new Error("密钥交换超时");
      }
    }

    const encrypted = await this.ratchetSessions[targetUserId].encrypt(message);
    await this.saveKeysToStorage();

    const chatMessage = {
      msg_type: "message",
      from: this.userId,
      to: targetUserId,
      content: encrypted.ciphertext,
      iv: encrypted.iv,
      pn: encrypted.pn,
      n: encrypted.n,
      dh: encrypted.dh,
    };

    this.ws.send(JSON.stringify(chatMessage));

    const msg: Message = {
      from: this.userId!,
      to: targetUserId,
      content: message,
      timestamp: new Date(),
      isSent: true,
    };

    if (!this.chatSessions[targetUserId]) {
      this.chatSessions[targetUserId] = {
        userId: targetUserId,
        messages: [],
      };
    }
    this.chatSessions[targetUserId].messages.push(msg);
    this.chatSessions[targetUserId].lastMessage = msg;

    return msg;
  }

  getChatSessions(): ChatSession[] {
    return Object.values(this.chatSessions);
  }

  getMessages(userId: string): Message[] {
    return this.chatSessions[userId]?.messages || [];
  }

  private async saveKeysToStorage() {
    try {
      const sessionsData: any = {};

      for (const [userId, session] of Object.entries(this.ratchetSessions)) {
        sessionsData[userId] = await session.exportState();
      }

      const privateKeyJwk = this.privateKey ? await crypto.subtle.exportKey("jwk", this.privateKey) : null;
      const publicKeyJwk = this.publicKey ? await crypto.subtle.exportKey("jwk", this.publicKey) : null;

      const dataToStore = {
        privateKey: privateKeyJwk,
        publicKey: publicKeyJwk,
        sessions: sessionsData,
        token: this.token,
      };

      sessionStorage.setItem("chat_keys", JSON.stringify(dataToStore));
    } catch (error) {
      console.error("保存失败:", error);
    }
  }

  private loadKeysFromStorage(): boolean {
    try {
      const storedData = sessionStorage.getItem("chat_keys");
      if (!storedData) return false;

      const dataToLoad = JSON.parse(storedData);

      if (dataToLoad.privateKey) {
        crypto.subtle.importKey("jwk", dataToLoad.privateKey, { name: "ECDH", namedCurve: "P-256" }, true, ["deriveBits"]).then((key) => {
          this.privateKey = key;
        });
      }

      if (dataToLoad.publicKey) {
        crypto.subtle.importKey("jwk", dataToLoad.publicKey, { name: "ECDH", namedCurve: "P-256" }, true, []).then((key) => {
          this.publicKey = key;
        });
      }

      if (dataToLoad.sessions) {
        for (const [userId, sessionState] of Object.entries(dataToLoad.sessions)) {
          const session = new DoubleRatchetSession();
          session.importState(sessionState).then(() => {
            this.ratchetSessions[userId] = session;
          });
        }
      }

      if (dataToLoad.token) {
        this.token = dataToLoad.token;
      }

      return true;
    } catch (error) {
      console.error("加载失败:", error);
      return false;
    }
  }

  disconnect() {
    if (this.ws) {
      this.ws.close();
      this.ws = null;
    }
  }
}
