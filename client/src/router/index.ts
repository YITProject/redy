import { createRouter, createWebHistory } from 'vue-router';
import Login from '../views/Login.vue';
import Chat from '../views/Chat.vue';

const routes = [
  { path: '/', component: Login },
  { path: '/chat', component: Chat }
];

const router = createRouter({
  history: createWebHistory(),
  routes
});

router.beforeEach((to, from, next) => {
  const token = localStorage.getItem('token');
  if (to.path === '/chat' && !token) {
    next('/');
  } else if (to.path === '/' && token) {
    next('/chat');
  } else {
    next();
  }
});

export default router;