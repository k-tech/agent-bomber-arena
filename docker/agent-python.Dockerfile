# Runs one of the example Python agents.  AGENT=strategic_agent|survival_agent|random_agent
FROM python:3.13-slim
WORKDIR /agent
COPY sdk/python ./
ENV AGENT=strategic_agent PORT=9001
EXPOSE 9001
CMD ["sh", "-c", "python3 examples/${AGENT}.py --port ${PORT}"]
