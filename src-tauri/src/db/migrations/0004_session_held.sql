-- 拖着调时间时按住了多久（#126）：毫秒，不算学习，统计学习时长时扣掉。
-- 按住时计时不断开，一次计时始终只有一条记录；都发生在这条记录开始的那一天。
ALTER TABLE sessions ADD COLUMN held_ms INTEGER NOT NULL DEFAULT 0 CHECK (held_ms >= 0);
