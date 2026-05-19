<script setup lang="ts">
import { ref, onMounted, onUnmounted, watch } from 'vue';
import { useRouter } from 'vue-router';
import { ChatService, type Message, type ChatSession } from '../services/chat';

const router = useRouter();
const chatService = new ChatService();

const currentUserId = localStorage.getItem('username') || '';
const status = ref<'disconnected' | 'connecting' | 'connected'>('disconnected');
const selectedSession = ref<string | null>(null);
const messageInput = ref('');
const targetUserInput = ref('');
const chatSessions = ref<ChatSession[]>([]);
const error = ref('');

const getCurrentSession = () => {
  if (!selectedSession.value) return null;
  return chatSessions.value.find(s => s.userId === selectedSession.value);
};

const sendMessage = async () => {
  const target = selectedSession.value || targetUserInput.value;
  if (!target || !messageInput.value) return;

  try {
    const msg = await chatService.sendMessage(target, messageInput.value);
    chatSessions.value = chatService.getChatSessions();
    messageInput.value = '';
  } catch (e: any) {
    error.value = e.message || '发送失败';
  }
};

const startChat = (userId: string) => {
  selectedSession.value = userId;
  targetUserInput.value = userId;
};

const handleLogout = () => {
  chatService.disconnect();
  localStorage.removeItem('token');
  localStorage.removeItem('username');
  sessionStorage.removeItem('chat_keys');
  router.push('/');
};

const formatTime = (date: Date) => {
  return date.toLocaleTimeString('zh-CN', { hour: '2-digit', minute: '2-digit' });
};

onMounted(async () => {
  const token = localStorage.getItem('token');
  if (!token || !currentUserId) {
    router.push('/');
    return;
  }

  chatService.setOnStatusChangeCallback((newStatus) => {
    status.value = newStatus;
  });

  chatService.setOnMessageCallback((data) => {
    if (data.type === 'new_message') {
      chatSessions.value = chatService.getChatSessions();
    } else if (data.type === 'error') {
      error.value = data.content;
    }
  });

  try {
    await chatService.connect(currentUserId, token);
  } catch (e) {
    console.error('连接失败:', e);
    router.push('/');
  }
});

onUnmounted(() => {
  chatService.disconnect();
});
</script>

<template>
  <div class="h-screen bg-[#0F0F0F] flex overflow-hidden">
    <!-- 侧边导航栏 -->
    <div class="w-16 bg-[#1A1A1A] flex flex-col items-center py-6 gap-6 border-r border-[#333333]">
      <div class="w-10 h-10 rounded-full bg-gradient-to-br from-blue-500 to-purple-600 flex items-center justify-center text-white font-bold text-lg">
        {{ currentUserId.charAt(0).toUpperCase() }}
      </div>
      <div class="flex flex-col gap-5 text-[#9CA3AF]">
        <button class="p-2 rounded-lg hover:bg-[#272727] hover:text-white transition-colors">
          <svg class="w-6 h-6" fill="currentColor" viewBox="0 0 24 24">
            <path d="M3 12h18M12 3v18"></path>
          </svg>
        </button>
        <button class="p-2 rounded-lg bg-[#272727] text-white">
          <svg class="w-6 h-6" fill="none" stroke="currentColor" stroke-width="2" viewBox="0 0 24 24">
            <path
              d="M8 10h.01M12 10h.01M16 10h.01M9 16H5a2 2 0 01-2-2V6a2 2 0 012-2h14a2 2 0 012 2v8a2 2 0 01-2 2h-5l-5 5v-5z">
            </path>
          </svg>
        </button>
        <button @click="handleLogout" class="p-2 rounded-lg hover:bg-[#272727] hover:text-white transition-colors"
          title="退出登录">
          <svg class="w-6 h-6" fill="none" stroke="currentColor" stroke-width="2" viewBox="0 0 24 24">
            <path d="M17 16l4-4m0 0l-4-4m4 4H7m6 4v1a3 3 0 01-3 3H6a3 3 0 01-3-3V7a3 3 0 013-3h4a3 3 0 013 3v1"></path>
          </svg>
        </button>
      </div>
    </div>

    <!-- 会话列表栏 -->
    <div class="w-72 bg-[#1A1A1A] border-r border-[#333333] flex flex-col">
      <div class="p-4 border-b border-[#333333]">
        <div class="flex justify-between items-center">
          <h2 class="text-xl font-semibold text-white">消息</h2>
          <div class="flex items-center gap-2">
            <span class="w-2 h-2 rounded-full"
              :class="status === 'connected' ? 'bg-green-500' : (status === 'connecting' ? 'bg-yellow-500' : 'bg-red-500')"></span>
            <span class="text-xs text-[#9CA3AF]">
              {{ status === 'connected' ? '在线' : (status === 'connecting' ? '连接中' : '离线') }}
            </span>
          </div>
        </div>
        <div class="mt-3">
          <input v-model="targetUserInput" type="text" placeholder="搜索或输入用户ID"
            class="w-full bg-[#272727] rounded-lg px-3 py-2 text-sm text-white placeholder-[#9CA3AF] outline-none border border-[#333333] focus:border-[#4B5563]"
            @keyup.enter="startChat(targetUserInput)" />
        </div>
      </div>
      <div class="flex-1 overflow-y-auto" style="scrollbar-width: thin; scrollbar-color: #444 #0F0F0F;">
        <div class="px-2 py-2">
          <p class="text-xs text-[#9CA3AF] px-2 py-1">最近对话</p>
          <div v-for="session in chatSessions" :key="session.userId" @click="startChat(session.userId)"
            class="flex items-center gap-3 px-2 py-3 rounded-lg cursor-pointer transition-colors"
            :class="selectedSession === session.userId ? 'bg-[#272727]' : 'hover:bg-[#272727]'">
            <div
              class="w-11 h-11 rounded-full bg-gradient-to-br from-blue-500 to-purple-600 flex items-center justify-center text-white font-medium shrink-0">
              {{ session.userId.charAt(0).toUpperCase() }}
            </div>
            <div class="flex-1 min-w-0">
              <div class="flex justify-between">
                <span class="font-medium text-white">{{ session.userId }}</span>
                <span v-if="session.lastMessage" class="text-xs text-[#9CA3AF]">
                  {{ formatTime(session.lastMessage.timestamp) }}
                </span>
              </div>
              <p class="text-sm text-[#9CA3AF] truncate">
                {{ session.lastMessage?.content || '暂无消息' }}
              </p>
            </div>
          </div>
        </div>
      </div>
    </div>

    <!-- 主聊天内容区 -->
    <div class="flex-1 flex flex-col">
      <!-- 聊天头部 -->
      <div class="h-16 border-b border-[#333333] flex items-center justify-between px-5">
        <div class="flex items-center gap-3">
          <div v-if="selectedSession"
            class="w-9 h-9 rounded-full bg-linear-to-br from-blue-500 to-purple-600 flex items-center justify-center text-white font-medium">
            {{ selectedSession.charAt(0).toUpperCase() }}
          </div>
          <div>
            <p class="font-medium text-white">{{ selectedSession }}</p>
          </div>
        </div>
        <div class="flex gap-4 text-[#9CA3AF]">
          <span class="cursor-pointer hover:text-white">...</span>
        </div>
      </div>

      <!-- 聊天记录区域 -->
      <div class="flex-1 p-5 overflow-y-auto space-y-6" style="scrollbar-width: thin; scrollbar-color: #444 #0F0F0F;">
        <div v-if="!selectedSession" class="flex items-center justify-center h-full">
          <div class="text-center text-[#9CA3AF]">
            <div class="w-16 h-16 rounded-full bg-[#272727] flex items-center justify-center mx-auto mb-4">
              <svg class="w-8 h-8" fill="none" stroke="currentColor" stroke-width="2" viewBox="0 0 24 24">
                <path
                  d="M8 10h.01M12 10h.01M16 10h.01M9 16H5a2 2 0 01-2-2V6a2 2 0 012-2h14a2 2 0 012 2v8a2 2 0 01-2 2h-5l-5 5v-5z">
                </path>
              </svg>
            </div>
            <p>选择会话或输入用户ID开始聊天</p>
          </div>
        </div>

        <template v-else>
          <div v-for="(msg, index) in getCurrentSession()?.messages" :key="index" class="flex items-start gap-3"
            :class="msg.isSent ? 'justify-end' : ''">
            <template v-if="!msg.isSent">
              <div
                class="w-8 h-8 rounded-full bg-gradient-to-br from-blue-500 to-purple-600 flex items-center justify-center text-white text-sm font-medium shrink-0">
                {{ msg.from.charAt(0).toUpperCase() }}
              </div>
              <div class="max-w-xl">
                <div class="bg-[#272727] rounded-xl rounded-tl-none px-4 py-3">
                  <p class="text-[#E5E5E5]">{{ msg.content }}</p>
                </div>
                <span class="text-xs text-[#9CA3AF] mt-1 block">{{ formatTime(msg.timestamp) }}</span>
              </div>
            </template>
            <template v-else>
              <div class="max-w-xl text-right">
                <div class="bg-white text-black rounded-xl rounded-tr-none px-4 py-3">
                  <p>{{ msg.content }}</p>
                </div>
                <div class="flex items-center justify-end gap-1 mt-1">
                  <span class="text-xs text-[#9CA3AF]">{{ formatTime(msg.timestamp) }}</span>
                  <span class="text-xs text-green-500 flex items-center gap-0.5">
                    <svg class="w-3 h-3" fill="none" viewBox="0 0 24 24" stroke="currentColor">
                      <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2"
                        d="M12 15v2m-6 4h12a2 2 0 002-2v-6a2 2 0 00-2-2H6a2 2 0 00-2 2v6a2 2 0 002 2zm10-10V7a4 4 0 00-8 0v4h8z">
                      </path>
                    </svg>
                  </span>
                </div>
              </div>
            </template>
          </div>
        </template>

        <div v-if="error" class="text-red-400 text-sm text-center bg-red-900/30 py-2 rounded-lg">
          {{ error }}
        </div>
      </div>

      <!-- 底部输入框 -->
      <div class="p-4 border-t border-[#333333]">
        <div class="flex items-center gap-3 bg-[#272727] rounded-full px-4 py-3">
          <span class="text-[#9CA3AF] cursor-pointer hover:text-white">+</span>
          <input v-model="messageInput" type="text" placeholder="输入消息..."
            class="flex-1 bg-transparent outline-none text-white placeholder-[#9CA3AF]"
            :disabled="!selectedSession && !targetUserInput" @keyup.enter="sendMessage" />
          <button @click="sendMessage" :disabled="!messageInput || (!selectedSession && !targetUserInput)"
            class="w-8 h-8 rounded-full bg-white text-black flex items-center justify-center hover:bg-gray-200 transition-colors disabled:opacity-50 disabled:cursor-not-allowed">
            ➤
          </button>
        </div>
      </div>
    </div>
  </div>
</template>