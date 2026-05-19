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

// 好友相关状态
const showAddFriendModal = ref(false);
const showFriendRequestsModal = ref(false);
const searchUsername = ref('');
const friendRequests = ref<any[]>([]);
const friends = ref<any[]>([]);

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

// 好友功能
const searchedUser = ref<any>(null);
const searchError = ref('');

// 获取好友请求列表
const fetchFriendRequests = async () => {
  try {
    const token = localStorage.getItem('token');
    const response = await fetch('http://localhost:8080/api/friend-requests', {
      headers: {
        'Authorization': token ? `Bearer ${token}` : '',
        'X-Username': currentUserId
      }
    });
    
    if (response.ok) {
      friendRequests.value = await response.json();
    }
  } catch (e) {
    console.error('获取好友请求失败:', e);
  }
};

const handleSearchUser = async () => {
  if (!searchUsername.value) return;
  
  // 防止搜索自己
  if (searchUsername.value.toLowerCase() === currentUserId.toLowerCase()) {
    searchError.value = '不能添加自己为好友';
    searchedUser.value = null;
    return;
  }
  
  searchError.value = '';
  
  try {
    const token = localStorage.getItem('token');
    const response = await fetch('http://localhost:8080/api/search-user', {
      method: 'POST',
      headers: {
        'Content-Type': 'application/json',
        'Authorization': token ? `Bearer ${token}` : ''
      },
      body: JSON.stringify({ username: searchUsername.value })
    });
    
    if (response.ok) {
      const data = await response.json();
      searchedUser.value = data;
    } else {
      searchedUser.value = null;
      searchError.value = '用户不存在';
    }
  } catch (e) {
    console.error('搜索用户失败:', e);
    searchedUser.value = null;
    searchError.value = '搜索失败，请稍后重试';
  }
};

const handleSendFriendRequest = async () => {
  if (!searchedUser.value) return;
  
  try {
    const token = localStorage.getItem('token');
    const response = await fetch('http://localhost:8080/api/send-friend-request', {
      method: 'POST',
      headers: {
        'Content-Type': 'application/json',
        'Authorization': token ? `Bearer ${token}` : '',
        'X-Username': currentUserId
      },
      body: JSON.stringify({ to_username: searchedUser.value.username })
    });
    
    if (response.ok) {
      alert('好友请求已发送！');
      showAddFriendModal.value = false;
      searchUsername.value = '';
      searchedUser.value = null;
      searchError.value = '';
    } else {
      const data = await response.json();
      alert(data.error || '发送失败，请稍后重试');
    }
  } catch (e) {
    console.error('发送好友请求失败:', e);
    alert('发送失败，请稍后重试');
  }
};

const handleAcceptFriendRequest = async (request: any) => {
  try {
    const token = localStorage.getItem('token');
    const response = await fetch('http://localhost:8080/api/respond-friend-request', {
      method: 'POST',
      headers: {
        'Content-Type': 'application/json',
        'Authorization': token ? `Bearer ${token}` : '',
        'X-Username': currentUserId
      },
      body: JSON.stringify({ request_id: request.id, accept: true })
    });
    
    if (response.ok) {
      alert('已接受好友请求！');
      // 刷新好友请求列表
      fetchFriendRequests();
    } else {
      const data = await response.json();
      alert(data.error || '操作失败，请稍后重试');
    }
  } catch (e) {
    console.error('接受好友请求失败:', e);
    alert('操作失败，请稍后重试');
  }
};

const handleRejectFriendRequest = async (request: any) => {
  try {
    const token = localStorage.getItem('token');
    const response = await fetch('http://localhost:8080/api/respond-friend-request', {
      method: 'POST',
      headers: {
        'Content-Type': 'application/json',
        'Authorization': token ? `Bearer ${token}` : '',
        'X-Username': currentUserId
      },
      body: JSON.stringify({ request_id: request.id, accept: false })
    });
    
    if (response.ok) {
      alert('已拒绝好友请求');
      // 刷新好友请求列表
      fetchFriendRequests();
    } else {
      const data = await response.json();
      alert(data.error || '操作失败，请稍后重试');
    }
  } catch (e) {
    console.error('拒绝好友请求失败:', e);
    alert('操作失败，请稍后重试');
  }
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
    // 获取好友请求
    fetchFriendRequests();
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
        <button class="p-2 rounded-lg bg-[#272727] text-white" title="消息">
          <svg class="w-6 h-6" fill="none" stroke="currentColor" stroke-width="2" viewBox="0 0 24 24">
            <path
              d="M8 10h.01M12 10h.01M16 10h.01M9 16H5a2 2 0 01-2-2V6a2 2 0 012-2h14a2 2 0 012 2v8a2 2 0 01-2 2h-5l-5 5v-5z">
            </path>
          </svg>
        </button>
        <button @click="showAddFriendModal = true" class="p-2 rounded-lg hover:bg-[#272727] hover:text-white transition-colors relative" title="添加好友">
          <svg class="w-6 h-6" fill="none" stroke="currentColor" stroke-width="2" viewBox="0 0 24 24">
            <path d="M18 9v3m0 0v3m0-3h3m-3 0h-3m-2-5a4 4 0 11-8 0 4 4 0 018 0zM3 20a6 6 0 0112 0v1H3v-1z"></path>
          </svg>
          <span v-if="friendRequests.length > 0" class="absolute top-0 right-0 w-2 h-2 bg-red-500 rounded-full"></span>
        </button>
        <button @click="showFriendRequestsModal = true; fetchFriendRequests();" class="p-2 rounded-lg hover:bg-[#272727] hover:text-white transition-colors" title="好友请求">
          <svg class="w-6 h-6" fill="none" stroke="currentColor" stroke-width="2" viewBox="0 0 24 24">
            <path d="M12 4.354a4 4 0 110 5.292M15 21H3v-1a6 6 0 0112 0v1zm0 0h6v-1a6 6 0 00-9-5.197M13 7a4 4 0 11-8 0 4 4 0 018 0z"></path>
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

  <!-- 添加好友模态框 -->
  <div v-if="showAddFriendModal" class="fixed inset-0 bg-black/50 flex items-center justify-center z-50">
    <div class="bg-[#1A1A1A] rounded-xl p-6 w-full max-w-md border border-[#333333]">
      <div class="flex justify-between items-center mb-6">
        <h3 class="text-white text-lg font-semibold">添加好友</h3>
        <button @click="showAddFriendModal = false; searchedUser = null; searchUsername = ''; searchError = ''" class="text-[#9CA3AF] hover:text-white">
          <svg class="w-6 h-6" fill="none" stroke="currentColor" viewBox="0 0 24 24">
            <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M6 18L18 6M6 6l12 12"></path>
          </svg>
        </button>
      </div>
      <div class="space-y-4">
        <div>
          <label class="block text-[#9CA3AF] text-sm mb-3">用户名</label>
          <div class="flex gap-3">
            <input v-model="searchUsername" type="text" placeholder="输入用户名..."
              class="flex-1 bg-[#272727] rounded-lg px-4 py-3 text-white placeholder-[#6B7280] outline-none border border-[#333333] focus:border-[#4B5563]"
              @keyup.enter="handleSearchUser" />
            <button @click="handleSearchUser" class="bg-white text-black px-5 py-3 rounded-lg font-medium hover:bg-gray-200 transition-colors whitespace-nowrap">
              搜索
            </button>
          </div>
        </div>

        <!-- 错误提示 -->
        <div v-if="searchError" class="text-red-400 text-sm bg-red-900/30 border border-red-900 rounded-lg px-4 py-2">
          {{ searchError }}
        </div>

        <!-- 搜索结果显示 -->
        <div v-if="searchedUser && !searchError" class="bg-[#272727] rounded-lg p-5">
          <div class="flex items-center gap-4">
            <div class="w-14 h-14 rounded-full bg-gradient-to-br from-blue-500 to-purple-600 flex items-center justify-center text-white font-bold text-xl shrink-0">
              {{ searchedUser.username.charAt(0).toUpperCase() }}
            </div>
            <div class="flex-1 min-w-0">
              <p class="text-white font-semibold text-base">{{ searchedUser.username }}</p>
              <p class="text-[#9CA3AF] text-sm mt-1">点击下方按钮发送好友请求</p>
            </div>
          </div>
          <button @click="handleSendFriendRequest" class="w-full mt-5 bg-white text-black py-3 rounded-lg font-medium hover:bg-gray-200 transition-colors">
            发送好友请求
          </button>
        </div>

        <div v-if="!searchedUser && !searchError" class="flex justify-end gap-3 pt-2">
          <button @click="showAddFriendModal = false; searchedUser = null; searchUsername = ''; searchError = ''" class="bg-[#272727] text-white px-5 py-2 rounded-lg font-medium hover:bg-[#333333] transition-colors">
            取消
          </button>
        </div>
      </div>
    </div>
  </div>

  <!-- 好友请求模态框 -->
  <div v-if="showFriendRequestsModal" class="fixed inset-0 bg-black/50 flex items-center justify-center z-50">
    <div class="bg-[#1A1A1A] rounded-xl p-6 w-full max-w-md border border-[#333333]">
      <div class="flex justify-between items-center mb-4">
        <h3 class="text-white text-lg font-semibold">好友请求</h3>
        <div class="flex items-center gap-2">
          <button @click="fetchFriendRequests" class="text-[#9CA3AF] hover:text-white" title="刷新">
            <svg class="w-5 h-5" fill="none" stroke="currentColor" viewBox="0 0 24 24">
              <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M4 4v5h.582m15.356 2A8.001 8.001 0 004.582 9m0 0H9m11 11v-5h-.581m0 0a8.003 8.003 0 01-15.357-2m15.357 2H15"></path>
            </svg>
          </button>
          <button @click="showFriendRequestsModal = false" class="text-[#9CA3AF] hover:text-white">
            <svg class="w-6 h-6" fill="none" stroke="currentColor" viewBox="0 0 24 24">
              <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M6 18L18 6M6 6l12 12"></path>
            </svg>
          </button>
        </div>
      </div>
      <div class="space-y-3">
        <div v-if="friendRequests.length === 0" class="text-center text-[#9CA3AF] py-8">
          暂无好友请求
        </div>
        <div v-else v-for="request in friendRequests" :key="request.id"
          class="flex items-center justify-between p-3 bg-[#272727] rounded-lg">
          <div class="flex items-center gap-3">
            <div class="w-10 h-10 rounded-full bg-gradient-to-br from-blue-500 to-purple-600 flex items-center justify-center text-white font-medium">
              {{ request.from_username.charAt(0).toUpperCase() }}
            </div>
            <div>
              <p class="text-white font-medium">{{ request.from_username }}</p>
              <p class="text-[#9CA3AF] text-sm">请求添加你为好友</p>
            </div>
          </div>
          <div class="flex gap-2">
            <button @click="handleAcceptFriendRequest(request)"
              class="px-3 py-1 bg-green-500 text-white rounded text-sm hover:bg-green-600 transition-colors">
              接受
            </button>
            <button @click="handleRejectFriendRequest(request)"
              class="px-3 py-1 bg-gray-600 text-white rounded text-sm hover:bg-gray-700 transition-colors">
              拒绝
            </button>
          </div>
        </div>
      </div>
    </div>
  </div>
</template>