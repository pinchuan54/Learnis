import { describe, expect, it } from 'vitest';
import { WheelModel } from './wheelModel';

const settle = (model: WheelModel, dt = 8) => {
  for (let i = 0; i < 1000 && !model.settled; i++) model.step(dt);
};

describe('WheelModel', () => {
  it('不循环的停在两端', () => {
    const model = new WheelModel(6, false, 5);
    model.go(8);
    expect(model.value).toBe(5);
    model.go(-2);
    expect(model.value).toBe(0);
  });

  it('循环的首尾相连，画面停在目标上', () => {
    const model = new WheelModel(60, true, 0);
    model.go(-1);
    expect(model.value).toBe(59);
    settle(model);
    expect(model.pos).toBe(-1);
  });

  it('外面改数时走近的一边', () => {
    const model = new WheelModel(60, true, 59);
    model.moveTo(1);
    expect(model.target).toBe(61);
    model.moveTo(58);
    expect(model.target).toBe(58);
  });

  it('外面改得太远时先跳近', () => {
    const model = new WheelModel(100_000, false, 0);
    model.moveTo(99_999);
    expect(model.value).toBe(99_999);
    expect(model.target - model.pos).toBeLessThan(12);
  });

  it('慢慢拖动后停在最近的一格', () => {
    const model = new WheelModel(60, true, 10);
    model.grab(0);
    model.dragTo(1.8, 500);
    expect(model.value).toBe(12);
    model.release(700);
    expect(model.value).toBe(12);
  });

  it('甩动会多滑几格，但有上限', () => {
    const model = new WheelModel(60, true, 10);
    model.grab(0);
    model.dragTo(2, 10);
    model.release(15);
    expect(model.value).toBe(24);
  });

  it('拖出两端有阻力，松手回到端点', () => {
    const model = new WheelModel(6, false, 0);
    model.grab(0);
    model.dragTo(-2, 500);
    expect(model.pos).toBeCloseTo(-0.7);
    model.release(700);
    settle(model);
    expect(model.pos).toBe(0);
  });

  it('按住不动再松手，数不变', () => {
    const model = new WheelModel(60, true, 7);
    model.grab(0);
    model.release(300);
    expect(model.value).toBe(7);
  });

  it('同样的时间，走到的位置和刷新率无关', () => {
    const run = (dt: number) => {
      const model = new WheelModel(60, true, 0);
      model.go(5);
      for (let t = 0; t < 96; t += dt) model.step(dt);
      return model.pos;
    };
    expect(run(16)).toBeCloseTo(run(4));
  });
});
