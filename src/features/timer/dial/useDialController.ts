import { useQueryClient } from '@tanstack/react-query';
import { useEffect, useState } from 'react';
import { api } from '../../../api/client';
import { broadcastDataChanged } from '../../../api/dataChanged';
import { useToast } from '../../../components/ui/toast/ToastContext';
import { useWindowVisible } from '../../../hooks/useWindowVisible';
import { DialController, type DialServerState } from './controller';

/** 创建计时器拖动的控制器、按需驱动刷新，并在服务端数据或窗口可见性变化时同步给它 */
export function useDialController(state: DialServerState, continuous = false): DialController {
  const queryClient = useQueryClient();
  const toast = useToast();
  const visible = useWindowVisible();

  const [controller] = useState(
    () =>
      new DialController({
        stopTimer: () => api.stopTimer(),
        addCorrection: (planId, seconds, resume) => api.addCorrection(planId, seconds, resume),
        // 开始、暂停、调整之后：自己刷新，也通知悬浮窗刷新
        refresh: () => {
          broadcastDataChanged();
          return queryClient.invalidateQueries();
        },
      }),
  );

  useEffect(() => {
    controller.setErrorHandler((error) => toast.error(error));
  }, [controller, toast]);

  useEffect(() => {
    controller.setVisible(visible);
  }, [controller, visible]);

  useEffect(() => {
    controller.setContinuous(continuous);
  }, [controller, continuous]);

  useEffect(() => {
    controller.start();
    return () => controller.stop();
  }, [controller]);

  const { planId, targetSeconds, display, running, studiedSeconds, studiedAt, dayStartMs } = state;
  useEffect(() => {
    controller.setServer({
      planId,
      targetSeconds,
      display,
      running,
      studiedSeconds,
      studiedAt,
      dayStartMs,
    });
  }, [controller, planId, targetSeconds, display, running, studiedSeconds, studiedAt, dayStartMs]);

  return controller;
}
