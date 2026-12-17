"""冻结教师并在线蒸馏。挂靠头只随模型导出。"""
import torch
from model import Student, distill
from train_teacher import train, arguments
from infer_teacher_soft import DEVICE, Teacher, prepare, infer_teacher_soft, forward


def main():
    args = arguments(student=True)
    state = torch.load(args.out / "teacher_best.pt", map_location="cpu", weights_only=True)
    teacher = Teacher(state["backbone"])
    teacher.load_state_dict(state.pop("teacher"))
    teacher.to(DEVICE).eval().requires_grad_(False)
    student = Student()
    student.heads.attachment.requires_grad_(False)
    student.projection = torch.nn.Linear(768, 256)

    def loss(chunk, tokenizer, slots, weight):
        items = prepare(chunk, tokenizer, teacher)
        if not items:
            return []
        targets, hidden = infer_teacher_soft(teacher, items, slots)
        logits, words = forward(student, items, slots)
        return [distill(s, t, w, h, student.projection, row.label,
                        weight(row) if row.label is not None else 1.)
                for (row, *_), s, t, w, h in zip(items, logits, targets, words, hidden)]

    train(args, student, state, loss)


if __name__ == "__main__":
    main()
