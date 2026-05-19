<script setup lang="ts">
import { ref, reactive } from 'vue';
import { useRouter } from 'vue-router';

const isRegistering = ref(false);
const loading = ref(false);
const error = ref('');

const form = reactive({
  username: '',
  password: ''
});

const router = useRouter();

const toggleMode = () => {
  isRegistering.value = !isRegistering.value;
  error.value = '';
};

const handleSubmit = async () => {
  if (!form.username || !form.password) {
    error.value = '请填写所有字段';
    return;
  }

  loading.value = true;
  error.value = '';

  try {
    const endpoint = isRegistering.value
      ? 'http://localhost:8080/api/v1/auth/register'
      : 'http://localhost:8080/api/v1/auth/login';
    const response = await fetch(endpoint, {
      method: 'POST',
      headers: {
        'Content-Type': 'application/json'
      },
      body: JSON.stringify(form)
    });

    const data = await response.json();

    if (!response.ok) {
      throw new Error(data.error || '请求失败');
    }

    localStorage.setItem('token', data.token);
    localStorage.setItem('username', data.username);

    router.push('/chat');
  } catch (e: any) {
    error.value = e.message || '发生错误';
  } finally {
    loading.value = false;
  }
};
</script>

<template>
  <div class="min-h-screen bg-[#0F0F0F] flex items-center justify-center p-4">
    <div class="w-full max-w-md">
      <div class="text-center mb-8">
        <div class="w-16 h-16 rounded-full bg-white flex items-center justify-center text-black font-bold text-2xl mx-auto mb-4">
          X
        </div>
        <h1 class="text-2xl font-semibold text-white">XChat</h1>
        <p class="text-[#9CA3AF] mt-2">安全的端到端加密聊天</p>
      </div>

      <div class="bg-[#1A1A1A] rounded-2xl p-6 border border-[#333333]">
        <h2 class="text-xl font-medium text-white mb-6">
          {{ isRegistering ? '创建账户' : '登录' }}
        </h2>

        <form @submit.prevent="handleSubmit" class="space-y-4">
          <div>
            <label class="block text-sm text-[#9CA3AF] mb-2">用户名</label>
            <input
              v-model="form.username"
              type="text"
              class="w-full bg-[#272727] border border-[#333333] rounded-lg px-4 py-3 text-white placeholder-[#6B7280] focus:outline-none focus:border-[#4B5563] transition-colors"
              placeholder="输入用户名"
            />
          </div>

          <div>
            <label class="block text-sm text-[#9CA3AF] mb-2">密码</label>
            <input
              v-model="form.password"
              type="password"
              class="w-full bg-[#272727] border border-[#333333] rounded-lg px-4 py-3 text-white placeholder-[#6B7280] focus:outline-none focus:border-[#4B5563] transition-colors"
              placeholder="输入密码"
            />
          </div>

          <div v-if="error" class="text-red-400 text-sm bg-red-900/30 border border-red-900 rounded-lg px-4 py-2">
            {{ error }}
          </div>

          <button
            type="submit"
            :disabled="loading"
            class="w-full bg-white text-black font-medium py-3 rounded-lg hover:bg-gray-200 transition-colors disabled:opacity-50 disabled:cursor-not-allowed"
          >
            {{ loading ? '处理中...' : (isRegistering ? '注册' : '登录') }}
          </button>
        </form>

        <div class="mt-6 text-center">
          <span class="text-[#9CA3AF] text-sm">
            {{ isRegistering ? '已有账户?' : '没有账户?' }}
          </span>
          <button
            @click="toggleMode"
            class="text-white text-sm font-medium hover:underline ml-1"
          >
            {{ isRegistering ? '立即登录' : '立即注册' }}
          </button>
        </div>
      </div>
    </div>
  </div>
</template>