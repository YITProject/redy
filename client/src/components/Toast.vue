<template>
  <div class="fixed top-4 right-4 z-50 flex flex-col gap-2">
    <div
      v-for="(toast, index) in toasts"
      :key="toast.id"
      :class="[
        'px-4 py-3 rounded-lg shadow-lg flex items-center gap-3 min-w-80 animate-slide-in',
        toast.type === 'success' ? 'bg-green-500 text-white' :
        toast.type === 'error' ? 'bg-red-500 text-white' :
        toast.type === 'warning' ? 'bg-yellow-500 text-white' :
        'bg-[#272727] text-white border border-[#333333]'
      ]"
    >
      <span class="flex-1">{{ toast.message }}</span>
      <button @click="removeToast(toast.id)" class="text-white/80 hover:text-white">
        <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24">
          <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M6 18L18 6M6 6l12 12"></path>
        </svg>
      </button>
    </div>
  </div>
</template>

<script setup lang="ts">
import { ref } from 'vue';

interface Toast {
  id: number;
  message: string;
  type?: 'info' | 'success' | 'error' | 'warning';
}

const toasts = ref<Toast[]>([]);
let nextId = 1;

const showToast = (message: string, type: Toast['type'] = 'info', duration: number = 3000) => {
  const id = nextId++;
  toasts.value.push({ id, message, type });
  
  if (duration > 0) {
    setTimeout(() => {
      removeToast(id);
    }, duration);
  }
};

const removeToast = (id: number) => {
  const index = toasts.value.findIndex(t => t.id === id);
  if (index !== -1) {
    toasts.value.splice(index, 1);
  }
};

defineExpose({ showToast });
</script>

<style scoped>
@keyframes slideIn {
  from {
    transform: translateX(100%);
    opacity: 0;
  }
  to {
    transform: translateX(0);
    opacity: 1;
  }
}

.animate-slide-in {
  animation: slideIn 0.3s ease-out;
}
</style>
